//! MakerWorld has no public API and blocks plain HTTP requests (bot protection).
//! Its search page is therefore read with a driven Chromium-based browser (see browser.rs): a compatible
//! browser must be installed. Likes/downloads/price are not read in this mode.
//!
//! Laser mode reads the search page of the "Laser & Cut Models" section instead of the 3D models one
//! (`/search/laser-and-cut-models`): same page layout and same `/models/<id>` links.
use super::*;
use crate::browser;

pub struct MakerWorld {
    laser: bool,
}

impl MakerWorld {
    pub fn new() -> Self {
        Self { laser: false }
    }
    /// The "Laser & Cut Models" section (laser cutting / engraving files), not the 3D models.
    pub fn laser() -> Self {
        Self { laser: true }
    }
}

fn search_url(query: &str, laser: bool) -> String {
    let section = if laser { "search/laser-and-cut-models" } else { "search/models" };
    format!("https://makerworld.com/en/{section}?keyword={}", urlencoding::encode(query))
}

#[async_trait]
impl Provider for MakerWorld {
    async fn search(&self, query: &str, limit: usize, page: usize, _token: Option<&str>) -> Result<Vec<Model>> {
        let url = search_url(query, self.laser);
        let site = if self.laser { Site::MakerworldLaser } else { Site::Makerworld };
        let cards = browser::scrape_cards(url, r"/models/(\d+)", page * limit).await?;
        Ok(browser::page_slice(cards, limit, page)
            .into_iter()
            .map(|c| Model {
                site,
                id: c.id,
                title: c.title,
                author: String::new(),
                url: c.href,
                thumbnail: c.img,
                price: None,
                likes: None,
                downloads: None,
            })
            .collect())
    }
    // like / collections: to implement after inspecting the network calls of the signed-in site.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laser_mode_reads_the_laser_section() {
        assert_eq!(search_url("a&b c", false), "https://makerworld.com/en/search/models?keyword=a%26b%20c");
        assert_eq!(search_url("a&b c", true), "https://makerworld.com/en/search/laser-and-cut-models?keyword=a%26b%20c");
        assert!(MakerWorld::laser().laser && !MakerWorld::new().laser);
    }
}
