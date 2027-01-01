//! Atomm (atomm.com): xTool's community of laser cutting / engraving projects (SVG, DXF, XCS files).
//!
//! Atomm has no public API: its search page is a JavaScript application, so it is read with the background
//! browser (see browser.rs), like MakerWorld. Only the title, picture and link are read.
//!
//! The search page is `https://www.atomm.com/search-result?q=<words>&type=all`. If Atomm changes it, set the new address
//! in `PRINTSEARCH_ATOMM_SEARCH_URL`, with `{q}` where the search words go.
use super::*;
use crate::browser;

pub struct Atomm;

impl Atomm {
    pub fn new() -> Self {
        Self
    }
}

/// The search page of the website (`type=all`: projects and templates together); the language prefix of the address
/// (`/fr/`, `/de/`…) is optional. `PRINTSEARCH_ATOMM_SEARCH_URL` replaces it if Atomm ever changes it.
const DEFAULT_SEARCH_URL: &str = "https://www.atomm.com/search-result?q={q}&type=all";

/// `https://www.atomm.com/project/<id>-<slug>`, or a customizable template: `.../parametric-template/<id>-<slug>`.
/// Both kinds are laser projects; a language prefix such as `/fr/` does not matter (the pattern is not anchored).
const ID_RE: &str = r"/(?:project|parametric-template)/(\d+)-";

fn search_url(query: &str) -> String {
    let template = std::env::var("PRINTSEARCH_ATOMM_SEARCH_URL")
        .ok()
        .filter(|t| t.contains("{q}") && (t.starts_with("https://") || t.starts_with("http://")))
        .unwrap_or_else(|| DEFAULT_SEARCH_URL.to_string());
    template.replace("{q}", &urlencoding::encode(query))
}

#[async_trait]
impl Provider for Atomm {
    async fn search(&self, query: &str, limit: usize, page: usize, _token: Option<&str>) -> Result<Vec<Model>> {
        let cards = browser::scrape_cards(search_url(query), ID_RE, page * limit).await?;
        Ok(browser::page_slice(cards, limit, page)
            .into_iter()
            .map(|c| Model {
                site: Site::Atomm,
                id: model_id(&c.id, &c.href),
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
}

/// Projects and templates are numbered separately: keep both apart in the library.
fn model_id(id: &str, href: &str) -> String {
    if href.contains("/parametric-template/") {
        format!("t{id}")
    } else {
        id.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_url_is_encoded() {
        // (the environment variable is not set in the tests)
        assert_eq!(search_url("a&b c"), "https://www.atomm.com/search-result?q=a%26b%20c&type=all");
        assert_eq!(search_url("Noël"), "https://www.atomm.com/search-result?q=No%C3%ABl&type=all");
    }

    #[test]
    fn links_are_recognized() {
        // the same matching as the page reader (JavaScript), written with the standard library
        let is_card = |s: &str| {
            ["/project/", "/parametric-template/"].iter().any(|p| {
                s.split_once(p).is_some_and(|(_, rest)| {
                    let digits = rest.chars().take_while(char::is_ascii_digit).count();
                    digits > 0 && rest[digits..].starts_with('-')
                })
            })
        };
        assert!(is_card("/project/395689-christmas-bakery-svg"));
        assert!(is_card("https://www.atomm.com/fr/parametric-template/164824-portachiavi"));
        assert!(!is_card("/collection/16436-christmas-with-xtool-selected"));
        assert!(!is_card("/blog/3102-weekly-picks-vol-07"));
    }

    #[test]
    fn templates_get_their_own_identifier() {
        assert_eq!(model_id("12", "https://www.atomm.com/project/12-x"), "12");
        assert_eq!(model_id("12", "https://www.atomm.com/parametric-template/12-x"), "t12");
    }
}
