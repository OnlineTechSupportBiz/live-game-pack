// Ring Royale: the people in chat. Turns their names into something fit for a public screen and
// fetches their profile photos in the background. Initials stand in until a photo is ready.
use super::canvas::Lettering;
use super::gpu::Art;
use super::stage::Who;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PHOTO_SIZE: u32 = 128;
const MAX_PHOTOS: usize = 300;
const MAX_PEOPLE: usize = 4000;

struct Photo {
    n: u32,
    ready: bool,
    used: u64,
}

type Delivery = (u32, Option<Art>);

#[derive(Default)]
pub struct Viewers {
    people: HashMap<String, (String, Option<String>)>,
    photos: HashMap<String, Photo>,
    desk: Option<(Sender<(u32, String)>, Receiver<Delivery>)>,
    count: u32,
    clock: u64,
}

/// Styled letters such as "𝓜𝓪𝔂𝓪" or "Ｍａｙａ" become plain ones the fonts can draw.
fn plain(c: char) -> char {
    let u = c as u32;
    let from = |base: char, n: u32| char::from_u32(base as u32 + n).unwrap_or(c);
    match u {
        0xff01..=0xff5e => from('!', u - 0xff01),
        0x24b6..=0x24cf => from('A', u - 0x24b6),
        0x24d0..=0x24e9 => from('a', u - 0x24d0),
        0x1d400..=0x1d6a3 => {
            let n = (u - 0x1d400) % 52;
            if n < 26 { from('A', n) } else { from('a', n - 26) }
        }
        0x1d7ce..=0x1d7ff => from('0', (u - 0x1d7ce) % 10),
        _ => c,
    }
}

/// A name for the stage, or None when the fonts cannot show most of it.
fn stage_name(raw: &str, letters: Option<&Lettering>) -> Option<String> {
    let kept: String = raw.chars().map(plain).filter(|c| c.is_alphanumeric() || " _.-'".contains(*c)).collect();
    let shown = letters.map_or_else(|| kept.clone(), |l| l.drawable(&kept));
    let count = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).count();
    let (before, after) = (count(raw), count(&shown));
    if after == 0 || after * 2 < before {
        return None;
    }
    Some(shown.chars().take(22).collect::<String>().trim().to_string())
}

impl Viewers {
    /// Notes who is talking. Returns the name to use for them.
    pub fn meet(&mut self, id: &str, user: &Value, letters: Option<&Lettering>) -> String {
        let field = |k: &str| user.get(k).and_then(Value::as_str).unwrap_or("");
        let name = stage_name(field("name"), letters).or_else(|| stage_name(field("handle"), letters)).unwrap_or_else(|| "Fan".into());
        let photo = Some(field("avatar")).filter(|u| u.starts_with("https://") && u.len() < 2000).map(str::to_string);
        if self.people.len() > MAX_PEOPLE {
            self.people.clear();
        }
        let old = self.people.get(id).and_then(|p| p.1.clone());
        self.people.insert(id.to_string(), (name.clone(), photo.or(old)));
        name
    }

    pub fn who(&mut self, id: &str, saved_name: &str) -> Who {
        let (name, link) = self.people.get(id).cloned().unwrap_or_else(|| (saved_name.to_string(), None));
        Who { key: id.to_string(), name, photo: link.and_then(|l| self.photo(&l)) }
    }

    fn photo(&mut self, link: &str) -> Option<u32> {
        self.clock += 1;
        if let Some(p) = self.photos.get_mut(link) {
            p.used = self.clock;
            return p.ready.then_some(p.n);
        }
        self.count += 1;
        let n = self.count;
        let desk = self.desk.get_or_insert_with(open_desk);
        if desk.0.send((n, link.to_string())).is_ok() {
            self.photos.insert(link.to_string(), Photo { n, ready: false, used: self.clock });
        }
        None
    }

    /// Photos that finished loading since the last call.
    pub fn arrived(&mut self) -> Vec<(u32, Art)> {
        let Some((_, inbox)) = &self.desk else { return Vec::new() };
        let mut fresh = Vec::new();
        while let Ok((n, art)) = inbox.try_recv() {
            let (Some(art), Some(p)) = (art, self.photos.values_mut().find(|p| p.n == n)) else { continue };
            p.ready = true;
            fresh.push((n, art));
        }
        fresh
    }

    /// Photos nobody has needed for the longest time, once there are too many.
    pub fn retire(&mut self) -> Vec<u32> {
        if self.photos.len() <= MAX_PHOTOS {
            return Vec::new();
        }
        let mut old: Vec<(u64, String)> = self.photos.iter().map(|(k, p)| (p.used, k.clone())).collect();
        old.sort_unstable();
        old.into_iter().take(MAX_PHOTOS / 3).filter_map(|(_, k)| self.photos.remove(&k)).map(|p| p.n).collect()
    }
}

fn open_desk() -> (Sender<(u32, String)>, Receiver<Delivery>) {
    let (ask, orders) = channel::<(u32, String)>();
    let (deliver, inbox) = channel();
    let orders = Arc::new(Mutex::new(orders));
    for _ in 0..2 {
        let (orders, deliver) = (orders.clone(), deliver.clone());
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(8)).redirects(3).https_only(true).build();
            loop {
                let order = orders.lock().map(|o| o.recv());
                let Ok(Ok((n, link))) = order else { break };
                if deliver.send((n, fetch(&agent, &link))).is_err() {
                    break;
                }
            }
        });
    }
    (ask, inbox)
}

fn fetch(agent: &ureq::Agent, link: &str) -> Option<Art> {
    let mut bytes = Vec::new();
    agent.get(link).call().ok()?.into_reader().take(4_000_000).read_to_end(&mut bytes).ok()?;
    develop(&bytes)
}

/// Decodes a photo and crops it to a small square.
fn develop(bytes: &[u8]) -> Option<Art> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(4096), Some(4096), Some(96 << 20));
    reader.limits(limits);
    let photo = reader.decode().ok()?.resize_to_fill(PHOTO_SIZE, PHOTO_SIZE, image::imageops::FilterType::Triangle);
    Some(Art::new(photo.to_rgba8()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_are_fit_for_the_screen() {
        let letters = Lettering::new();
        let name = |n: &str, handle: &str| Viewers::default().meet("1", &json!({"name": n, "handle": handle}), Some(&letters));
        assert_eq!(name("Maya R.", ""), "Maya R.");
        assert_eq!(name("🔥 Big   Tex 🔥", ""), "Big Tex");
        assert_eq!(name("𝓜𝓪𝔂𝓪 Ｒ", ""), "Maya R");
        assert_eq!(name("José Núñez", ""), "José Núñez");
        assert_eq!(name("Дмитрий", ""), "Дмитрий");
        assert_eq!(name("さくら", "sakura_live"), "sakura_live");
        assert_eq!(name("مريم", "mariam.92"), "mariam.92");
        assert_eq!(name("🔥🔥", ""), "Fan");
        assert_eq!(name("", ""), "Fan");
        assert_eq!(name("a very long name that never ends", ""), "a very long name that");
    }

    #[test]
    fn photos_decode_to_a_square_and_junk_does_not() {
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(300, 200, image::Rgb([200, 40, 90])).write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Jpeg).unwrap();
        let art = develop(&bytes).expect("a jpeg photo");
        assert_eq!((art.width, art.height), (PHOTO_SIZE, PHOTO_SIZE));
        assert!(develop(b"<html>not a photo</html>").is_none());
        assert!(develop(&bytes[..40]).is_none());
        let mut v = Viewers::default();
        v.meet("1", &json!({"name": "Ana", "avatar": "http://example.com/a.jpg"}), None);
        assert!(v.who("1", "").photo.is_none() && v.desk.is_none(), "only secure links are fetched");
    }
}
