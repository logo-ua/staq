//! ZIP files made in the last century do not say in what alphabet their names
//! are written. This reads the raw names and guesses.

use crate::seven::Source;
use std::io::SeekFrom;

const MOST: u64 = 256 << 20;

pub struct Name {
    raw: Vec<u8>,
    clear: bool,
    pub crc: u32,
    pub size: u32,
}

fn u16_at(b: &[u8], at: usize) -> usize {
    u16::from_le_bytes([b[at], b[at + 1]]) as usize
}
fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

/// The names in the order of the table at the end of the file. Nothing when all
/// of them are clear, or the file is too unusual.
pub fn doubtful(file: &mut dyn Source) -> Option<Vec<Name>> {
    let size = file.seek(SeekFrom::End(0)).ok()?;
    let mut tail = vec![0; size.min(66_000) as usize];
    file.seek(SeekFrom::Start(size - tail.len() as u64)).ok()?;
    file.read_exact(&mut tail).ok()?;
    let end = (0..tail.len().checked_sub(21)?).rev().find(|i| tail[*i..].starts_with(b"PK\x05\x06"))?;
    let (length, mut start) = (u32_at(&tail, end + 12) as u64, u32_at(&tail, end + 16) as u64);
    if start == u32::MAX as u64 || length == u32::MAX as u64 || length > MOST {
        return None; // big modern archives write their names properly
    }
    // something may have been put in front of the archive
    let real = (size - tail.len() as u64 + end as u64).checked_sub(length)?;
    if real != start {
        start = real;
    }
    let mut table = vec![0; length as usize];
    file.seek(SeekFrom::Start(start)).ok()?;
    file.read_exact(&mut table).ok()?;

    let mut names = Vec::new();
    let mut at = 0;
    while at + 46 <= table.len() && table[at..].starts_with(b"PK\x01\x02") {
        let (name, extra, comment) = (u16_at(&table, at + 28), u16_at(&table, at + 30), u16_at(&table, at + 32));
        let raw = table.get(at + 46..at + 46 + name)?.to_vec();
        let extra_at = at + 46 + name;
        let mut clear = u16_at(&table, at + 8) & 0x800 != 0 || raw.is_ascii();
        // a second, proper name may stand among the extras
        let mut e = extra_at;
        while !clear && e + 4 <= (extra_at + extra).min(table.len()) {
            clear = u16_at(&table, e) == 0x7075;
            e += 4 + u16_at(&table, e + 2);
        }
        names.push(Name { raw, clear, crc: u32_at(&table, at + 16), size: u32_at(&table, at + 24) });
        at = extra_at + extra + comment;
    }
    names.iter().any(|n| !n.clear).then_some(names)
}

/// Reads all doubtful names in one alphabet, the most fitting one.
pub fn read(names: &[Name]) -> Vec<Option<String>> {
    let doubt = || names.iter().filter(|n| !n.clear);
    if doubt().all(|n| std::str::from_utf8(&n.raw).is_ok()) {
        return names.iter().map(|n| (!n.clear).then(|| String::from_utf8_lossy(&n.raw).into_owned())).collect();
    }
    let count = |f: fn(u8) -> bool| doubt().flat_map(|n| &n.raw).filter(|b| f(**b)).count();
    let dos = count(|b| matches!(b, 0x80..=0xaf));
    let windows = count(|b| matches!(b, 0xc0..=0xdf | 0xf0..=0xff));
    // one strange letter among Latin ones is not Cyrillic at all
    let (mut alone, mut together) = (0, 0);
    for n in doubt() {
        for (i, b) in n.raw.iter().enumerate().filter(|(_, b)| **b >= 0x80) {
            let beside = [i.checked_sub(1), Some(i + 1)].into_iter().flatten().filter_map(|j| n.raw.get(j));
            let _ = b;
            for other in beside {
                alone += other.is_ascii_alphabetic() as usize;
                together += (*other >= 0x80) as usize;
            }
        }
    }
    let table = if alone > together { &CP850 } else if windows > dos { &CP1251 } else { &CP866 };
    let letters: Vec<char> = table.chars().collect();
    let decode = |raw: &[u8]| raw.iter().map(|b| if *b < 0x80 { *b as char } else { letters[*b as usize - 0x80] }).collect();
    names.iter().map(|n| (!n.clear).then(|| decode(&n.raw))).collect()
}

const CP866: &str = "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■\u{a0}";
const CP1251: &str = "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{98}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя";
const CP850: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";

#[cfg(test)]
mod tests {
    use super::*;

    fn names(raw: &[&[u8]]) -> Vec<Option<String>> {
        read(&raw.iter().map(|r| Name { raw: r.to_vec(), clear: r.is_ascii(), crc: 0, size: 0 }).collect::<Vec<_>>())
    }
    fn encode(text: &str, table: &str) -> Vec<u8> {
        text.chars().map(|c| if c.is_ascii() { c as u8 } else { table.chars().position(|t| t == c).unwrap() as u8 + 0x80 }).collect()
    }

    #[test]
    fn tables_are_complete() {
        for t in [CP866, CP1251, CP850] {
            assert_eq!(t.chars().count(), 128);
        }
    }

    #[test]
    fn alphabets_are_told_apart() {
        for text in ["Звіт за липень.doc", "договір №5.txt", "ЗОШИТ.TXT", "фото/море.jpg"] {
            assert_eq!(names(&[&encode(text, CP1251)]), [Some(text.into())]);
        }
        for text in ["Отчет за июль.doc", "договор.txt", "ЗОШИТ.TXT", "фото/море.jpg", "Їжак.doc"] {
            assert_eq!(names(&[&encode(text, CP866)]), [Some(text.into())]);
        }
        assert_eq!(names(&[&encode("Résumé.doc", CP850), &encode("Müller.txt", CP850)]), [Some("Résumé.doc".into()), Some("Müller.txt".into())]);
        assert_eq!(names(&["Море.jpg".as_bytes(), b"plain.txt"]), [Some("Море.jpg".into()), None]);
    }
}
