use std::io::Read;

use lzma_rust2::LzmaReader;
use mitsuki_module::anyhow::{Context, Result, bail};
use mitsuki_module::plan::Hash;

use crate::range::read_range;

const SIGNATURE: &[u8] = b"7z\xbc\xaf\x27\x1c";
const START_LEN: u64 = 32;
const NEXT_HEADER: usize = 12;
const LZMA: &[u8] = &[3, 1, 1];

const END: u8 = 0x00;
const HEADER: u8 = 0x01;
const MAIN_STREAMS: u8 = 0x04;
const FILES: u8 = 0x05;
const PACK_INFO: u8 = 0x06;
const UNPACK_INFO: u8 = 0x07;
const SUBSTREAMS: u8 = 0x08;
const SIZE: u8 = 0x09;
const CRC: u8 = 0x0a;
const FOLDER: u8 = 0x0b;
const UNPACK_SIZE: u8 = 0x0c;
const STREAM_COUNT: u8 = 0x0d;
const EMPTY_STREAM: u8 = 0x0e;
const NAMES: u8 = 0x11;
const PACKED_HEADER: u8 = 0x17;

/// A file listed in the index of a 7z archive.
pub struct Entry {
    pub name: String,
    /// The size once extracted.
    pub size: u64,
    /// The hash of the extracted file.
    pub hash: Hash,
}

/// Every file with content in the 7z archive at `url`.
/// Only the index of the archive is downloaded.
pub fn files(url: &str) -> Result<Vec<Entry>> {
    let start = read_range(url, 0, START_LEN)?;
    if !start.starts_with(SIGNATURE) {
        bail!("{url} is not a 7z archive");
    }
    let mut start = Cursor(&start[NEXT_HEADER..]);
    let (offset, len) = (start.u64()?, start.u64()?);
    let mut header = read_range(url, START_LEN + offset, len)?;
    while header.first() == Some(&PACKED_HEADER) {
        let streams = Streams::read(&mut Cursor(&header[1..]))?;
        header = streams.unpack_header(url)?;
    }
    entries(&mut Cursor(&header)).with_context(|| format!("the index of {url} is damaged"))
}

fn entries(header: &mut Cursor) -> Result<Vec<Entry>> {
    header.expect(HEADER)?;
    header.expect(MAIN_STREAMS)?;
    let streams = Streams::read(header)?;
    header.expect(FILES)?;
    let count = header.number()? as usize;
    let mut names = Vec::new();
    let mut empty = vec![false; count];
    loop {
        let property = header.byte()?;
        if property == END {
            break;
        }
        let len = header.number()? as usize;
        let mut data = Cursor(header.take(len)?);
        match property {
            EMPTY_STREAM => empty = data.bits(count)?,
            NAMES => {
                data.expect_inline()?;
                names = data.names(count)?;
            }
            _ => {}
        }
    }
    let filled = names.into_iter().zip(empty).filter(|(_, empty)| !empty);
    Ok(filled
        .zip(streams.contents)
        .map(|((name, _), content)| Entry {
            name,
            size: content.size,
            hash: content
                .crc32
                .map_or(Hash::None, |crc| Hash::Crc32(format!("{crc:08x}"))),
        })
        .collect())
}

struct Content {
    size: u64,
    crc32: Option<u32>,
}

#[derive(Default)]
struct Streams {
    pack_start: u64,
    pack_sizes: Vec<u64>,
    folders: Vec<Folder>,
    contents: Vec<Content>,
}

struct Folder {
    method: Vec<u8>,
    properties: Vec<u8>,
    outputs: usize,
    bound: Vec<usize>,
    size: u64,
    crc32: Option<u32>,
}

impl Streams {
    fn read(from: &mut Cursor) -> Result<Self> {
        let mut streams = Self::default();
        let mut split = false;
        loop {
            match from.byte()? {
                END => break,
                PACK_INFO => streams.read_packs(from)?,
                UNPACK_INFO => streams.read_folders(from)?,
                SUBSTREAMS => {
                    streams.read_contents(from)?;
                    split = true;
                }
                other => bail!("unknown stream section {other:#x}"),
            }
        }
        if !split {
            streams.contents = streams.folders.iter().map(Folder::content).collect();
        }
        Ok(streams)
    }

    fn read_packs(&mut self, from: &mut Cursor) -> Result<()> {
        self.pack_start = from.number()?;
        let count = from.number()? as usize;
        loop {
            match from.byte()? {
                END => return Ok(()),
                SIZE => self.pack_sizes = from.numbers(count)?,
                CRC => drop(from.checksums(count)?),
                other => bail!("unknown pack section {other:#x}"),
            }
        }
    }

    fn read_folders(&mut self, from: &mut Cursor) -> Result<()> {
        from.expect(FOLDER)?;
        let count = from.number()?;
        from.expect_inline()?;
        self.folders = (0..count)
            .map(|_| Folder::read(from))
            .collect::<Result<_>>()?;
        from.expect(UNPACK_SIZE)?;
        for folder in &mut self.folders {
            let sizes = from.numbers(folder.outputs)?;
            folder.size = (0..folder.outputs)
                .find(|output| !folder.bound.contains(output))
                .map(|output| sizes[output])
                .context("a folder without an output")?;
        }
        loop {
            match from.byte()? {
                END => return Ok(()),
                CRC => {
                    let checksums = from.checksums(self.folders.len())?;
                    for (folder, crc32) in self.folders.iter_mut().zip(checksums) {
                        folder.crc32 = crc32;
                    }
                }
                other => bail!("unknown folder section {other:#x}"),
            }
        }
    }

    fn read_contents(&mut self, from: &mut Cursor) -> Result<()> {
        let mut section = from.byte()?;
        let mut counts = vec![1; self.folders.len()];
        if section == STREAM_COUNT {
            counts = from.numbers(self.folders.len())?;
            section = from.byte()?;
        }
        let listed = section == SIZE;
        for (folder, &count) in self.folders.iter().zip(&counts) {
            if count == 1 {
                self.contents.push(folder.content());
                continue;
            }
            let mut left = folder.size;
            for index in 0..count {
                let size = if index + 1 == count {
                    left
                } else if listed {
                    from.number()?
                } else {
                    bail!("a folder doesn't list its sizes");
                };
                left = left.checked_sub(size).context("a folder is too small")?;
                self.contents.push(Content { size, crc32: None });
            }
        }
        if listed {
            section = from.byte()?;
        }
        if section == CRC {
            let mut unknown: Vec<_> = self
                .contents
                .iter_mut()
                .filter(|content| content.crc32.is_none())
                .collect();
            let checksums = from.checksums(unknown.len())?;
            for (content, crc32) in unknown.iter_mut().zip(checksums) {
                content.crc32 = crc32;
            }
            section = from.byte()?;
        }
        if section != END {
            bail!("unknown content section {section:#x}");
        }
        Ok(())
    }

    fn unpack_header(&self, url: &str) -> Result<Vec<u8>> {
        let folder = self.folders.first().context("no packed header")?;
        let size = self.pack_sizes.first().context("no packed header")?;
        if folder.method != LZMA {
            bail!("{url} packs its index with an unknown method");
        }
        let packed = read_range(url, START_LEN + self.pack_start, *size)?;
        let mut properties = Cursor(&folder.properties);
        let (props, dictionary) = (properties.byte()?, properties.u32()?);
        let mut header = Vec::new();
        LzmaReader::new_with_props(packed.as_slice(), folder.size, props, dictionary, None)?
            .read_to_end(&mut header)?;
        Ok(header)
    }
}

impl Folder {
    fn read(from: &mut Cursor) -> Result<Self> {
        let coders = from.number()?;
        let (mut inputs, mut outputs) = (0, 0);
        let (mut method, mut properties) = (Vec::new(), Vec::new());
        for _ in 0..coders {
            let flags = from.byte()?;
            method = from.take(usize::from(flags & 0x0f))?.to_vec();
            let is_complex = flags & 0x10 != 0;
            inputs += if is_complex { from.number()? } else { 1 };
            outputs += if is_complex { from.number()? } else { 1 };
            if flags & 0x20 != 0 {
                let len = from.number()? as usize;
                properties = from.take(len)?.to_vec();
            }
        }
        let pairs = outputs.checked_sub(1).context("a folder without coders")?;
        let mut bound = Vec::new();
        for _ in 0..pairs {
            from.number()?;
            bound.push(from.number()? as usize);
        }
        let packed = inputs
            .checked_sub(pairs)
            .context("a folder without input")?;
        if packed > 1 {
            from.numbers(packed as usize)?;
        }
        Ok(Self {
            method,
            properties,
            outputs: outputs as usize,
            bound,
            size: 0,
            crc32: None,
        })
    }

    fn content(&self) -> Content {
        Content {
            size: self.size,
            crc32: self.crc32,
        }
    }
}

struct Cursor<'a>(&'a [u8]);

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(len).context("cut short")?;
        self.0 = rest;
        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into()?))
    }

    fn number(&mut self) -> Result<u64> {
        let first = self.byte()?;
        let extra = first.leading_ones() as usize;
        let mut bytes = [0; 8];
        bytes[..extra].copy_from_slice(self.take(extra)?);
        if extra < 7 {
            bytes[extra] = first & (0x7f >> extra);
        }
        Ok(u64::from_le_bytes(bytes))
    }

    fn numbers(&mut self, count: usize) -> Result<Vec<u64>> {
        (0..count).map(|_| self.number()).collect()
    }

    fn bits(&mut self, count: usize) -> Result<Vec<bool>> {
        let bytes = self.take(count.div_ceil(8))?;
        Ok((0..count)
            .map(|at| bytes[at / 8] & (0x80 >> (at % 8)) != 0)
            .collect())
    }

    fn checksums(&mut self, count: usize) -> Result<Vec<Option<u32>>> {
        let known = match self.byte()? {
            0 => self.bits(count)?,
            _ => vec![true; count],
        };
        known
            .into_iter()
            .map(|known| known.then(|| self.u32()).transpose())
            .collect()
    }

    fn names(&mut self, count: usize) -> Result<Vec<String>> {
        (0..count)
            .map(|_| {
                let mut name = Vec::new();
                loop {
                    match u16::from_le_bytes(self.take(2)?.try_into()?) {
                        0 => return Ok(String::from_utf16(&name)?),
                        unit => name.push(unit),
                    }
                }
            })
            .collect()
    }

    fn expect(&mut self, wanted: u8) -> Result<()> {
        let found = self.byte()?;
        if found != wanted {
            bail!("expected section {wanted:#x} but found {found:#x}");
        }
        Ok(())
    }

    fn expect_inline(&mut self) -> Result<()> {
        if self.byte()? != 0 {
            bail!("the index keeps its data elsewhere");
        }
        Ok(())
    }
}
