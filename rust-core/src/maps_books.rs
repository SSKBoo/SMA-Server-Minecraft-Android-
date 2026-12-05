use bytes::Bytes;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

use crate::world::ChunkStore;

pub const MAP_WIDTH: usize = 128;
pub const MAP_HEIGHT: usize = 128;
pub const MAX_MAPS: usize = 256;

pub const MAX_BOOK_PAGES: usize = 50;
pub const MAX_CHARS_PER_PAGE: usize = 512;
pub const MAX_BOOK_TITLE_CHARS: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExplorerMap {
    pub map_id: i64,
    pub scale: u8,
    pub center_x: i32,
    pub center_z: i32,
    pub pixels: Vec<u8>,
}

impl ExplorerMap {
    pub fn new(map_id: i64, scale: u8, center_x: i32, center_z: i32) -> Self {
        Self {
            map_id,
            scale: scale.min(4),
            center_x,
            center_z,
            pixels: vec![0u8; MAP_WIDTH * MAP_HEIGHT],
        }
    }

    pub fn render_from_chunk_store(&mut self, store: &ChunkStore) {
        if self.pixels.len() != MAP_WIDTH * MAP_HEIGHT {
            self.pixels.resize(MAP_WIDTH * MAP_HEIGHT, 0);
        }
        let step = 1i32 << self.scale.min(4);
        let half = (MAP_WIDTH as i32 / 2) * step;
        let air = store.air_id();
        for pz in 0..MAP_HEIGHT {
            for px in 0..MAP_WIDTH {
                let wx = self.center_x - half + (px as i32) * step;
                let wz = self.center_z - half + (pz as i32) * step;
                let mut color = 1u8; // default grass/green
                for y in (0..=127).rev() {
                    let b = store.get_block(wx, y, wz);
                    if b != 0 && b != air {
                        color = ((b % 63) as u8).saturating_add(1);
                        break;
                    }
                }
                self.pixels[pz * MAP_WIDTH + px] = color;
            }
        }
    }

    /// `ClientboundMapItemData (0x43)`
    pub fn build_clientbound_map_item_data_bytes(&self) -> Bytes {
        let mut raw = Vec::with_capacity(32 + self.pixels.len());
        encode_varuint32(0x43, &mut raw);
        let z = ((self.map_id << 1) ^ (self.map_id >> 63)) as u64;
        encode_varuint64(z, &mut raw);
        encode_varuint32(0x02, &mut raw); // texture update flag
        raw.push(0); // dimension = Overworld
        raw.push(0); // locked = false
        raw.push(self.scale);
        encode_varint32(MAP_WIDTH as i32, &mut raw);
        encode_varint32(MAP_HEIGHT as i32, &mut raw);
        encode_varint32(0, &mut raw);
        encode_varint32(0, &mut raw);
        encode_varuint32(self.pixels.len() as u32, &mut raw);
        raw.extend_from_slice(&self.pixels);
        Bytes::from(raw)
    }
}

#[derive(Clone, Debug, Default)]
pub struct MapStore {
    pub maps: HashMap<i64, ExplorerMap>,
}

impl MapStore {
    pub fn get_or_create_rendered(
        &mut self,
        map_id: i64,
        scale: u8,
        center_x: i32,
        center_z: i32,
        store: &ChunkStore,
    ) -> Option<&ExplorerMap> {
        if self.maps.len() >= MAX_MAPS && !self.maps.contains_key(&map_id) {
            return None;
        }
        let m = self
            .maps
            .entry(map_id)
            .or_insert_with(|| ExplorerMap::new(map_id, scale, center_x, center_z));
        m.render_from_chunk_store(store);
        Some(m)
    }

    pub fn save_to_world_dir(&self, world_dir: &Path) -> std::io::Result<()> {
        let dir = world_dir.join("maps");
        std::fs::create_dir_all(&dir)?;
        for (&id, map) in &self.maps {
            let path = dir.join(format!("map_{}.json", id));
            let tmp = path.with_extension("json.tmp");
            let json = serde_json::to_vec(map).map_err(std::io::Error::other)?;
            std::fs::write(&tmp, json)?;
            std::fs::rename(&tmp, &path)?;
        }
        Ok(())
    }

    pub fn load_from_world_dir(&mut self, world_dir: &Path) -> usize {
        let dir = world_dir.join("maps");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return 0;
        };
        let mut count = 0usize;
        for entry in entries.flatten() {
            if self.maps.len() >= MAX_MAPS {
                break;
            }
            if let Ok(bytes) = std::fs::read(entry.path()) {
                if let Ok(m) = serde_json::from_slice::<ExplorerMap>(&bytes) {
                    if m.pixels.len() == MAP_WIDTH * MAP_HEIGHT {
                        self.maps.insert(m.map_id, m);
                        count += 1;
                    }
                }
            }
        }
        count
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EditableBook {
    pub pages: Vec<String>,
    pub signed: bool,
    pub title: String,
    pub author: String,
}

impl EditableBook {
    pub fn edit_page(&mut self, page_idx: usize, text: &str) -> bool {
        if self.signed || page_idx >= MAX_BOOK_PAGES {
            return false;
        }
        let bounded: String = text.chars().take(MAX_CHARS_PER_PAGE).collect();
        while self.pages.len() <= page_idx {
            self.pages.push(String::new());
        }
        self.pages[page_idx] = bounded;
        true
    }

    pub fn sign_book(&mut self, title: &str, author: &str) -> bool {
        if self.signed || title.trim().is_empty() || author.trim().is_empty() {
            return false;
        }
        self.title = title.trim().chars().take(MAX_BOOK_TITLE_CHARS).collect();
        self.author = author.trim().chars().take(MAX_BOOK_TITLE_CHARS).collect();
        self.signed = true;
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookEditAction {
    ReplacePage { page: usize, text: String },
    Sign { title: String, author: String },
}

/// Decodifica una carga útil simplificada de `BookEdit (0x61)`: `[action: u8][page_or_len...]`.
pub fn parse_book_edit_payload(body: &[u8]) -> Option<BookEditAction> {
    let action = *body.first()?;
    match action {
        0 => {
            let page = usize::from(*body.get(1)?);
            let len = usize::from(u16::from_le_bytes([*body.get(2)?, *body.get(3)?]));
            let end = 4usize.checked_add(len).filter(|&e| e <= body.len())?;
            let text = String::from_utf8_lossy(&body[4..end]).to_string();
            Some(BookEditAction::ReplacePage { page, text })
        }
        4 => {
            let tlen = usize::from(*body.get(1)?);
            let t_end = 2usize.checked_add(tlen).filter(|&e| e <= body.len())?;
            let title = String::from_utf8_lossy(&body[2..t_end]).to_string();
            let alen = usize::from(*body.get(t_end)?);
            let a_start = t_end + 1;
            let a_end = a_start.checked_add(alen).filter(|&e| e <= body.len())?;
            let author = String::from_utf8_lossy(&body[a_start..a_end]).to_string();
            Some(BookEditAction::Sign { title, author })
        }
        _ => None,
    }
}

fn encode_varuint32(mut v: u32, out: &mut Vec<u8>) {
    loop {
        if (v & !0x7f) == 0 {
            out.push(v as u8);
            return;
        }
        out.push(((v & 0x7f) | 0x80) as u8);
        v >>= 7;
    }
}

fn encode_varuint64(mut v: u64, out: &mut Vec<u8>) {
    loop {
        if (v & !0x7f) == 0 {
            out.push(v as u8);
            return;
        }
        out.push(((v & 0x7f) | 0x80) as u8);
        v >>= 7;
    }
}

fn encode_varint32(v: i32, out: &mut Vec<u8>) {
    encode_varuint32(((v << 1) ^ (v >> 31)) as u32, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_map_renders_persists_and_book_edit_signs_safely() {
        let store = ChunkStore::flat_for_test(0, 1, 2);
        let mut ms = MapStore::default();
        let m = ms.get_or_create_rendered(1, 0, 0, 0, &store).expect("map");
        assert_eq!(m.pixels.len(), 128 * 128);
        assert!(m.pixels.iter().all(|&p| p > 0));
        let pkt = m.build_clientbound_map_item_data_bytes();
        assert_eq!(pkt[0], 0x43);

        let tmp = std::env::temp_dir().join("bedrockdroid_test_maps_ola29");
        let _ = std::fs::remove_dir_all(&tmp);
        ms.save_to_world_dir(&tmp).expect("save maps");
        let mut ms2 = MapStore::default();
        assert_eq!(ms2.load_from_world_dir(&tmp), 1);
        let _ = std::fs::remove_dir_all(&tmp);

        // Libro editable con tope 50 páginas / 512 chars y firmado inmutable
        let mut book = EditableBook::default();
        assert!(!book.edit_page(50, "fuera de rango"));
        let long_text = "A".repeat(700);
        assert!(book.edit_page(0, &long_text));
        assert_eq!(book.pages[0].len(), MAX_CHARS_PER_PAGE);
        assert!(book.sign_book("Diario de Bedrock", "Steve"));
        assert!(!book.edit_page(0, "intento tras firmar"));
        assert!(!book.sign_book("Otro", "Alex"));
    }
}
