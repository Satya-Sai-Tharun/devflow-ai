//! What a model call costs. The prices are in prices.json, with the page and date of each.
//! "Unknown" is `None`, never zero (SPEC.md, limits).

use std::sync::LazyLock;

use serde::Deserialize;
use url::{Host, Url};

use super::Usage;
use crate::store::providers::ProviderKind;

/// The ports of the local servers in the presets: Ollama and LM Studio.
const LOCAL_PORTS: [u16; 2] = [11434, 1234];

#[derive(Deserialize)]
struct Table {
    pages: Vec<Page>,
}

#[derive(Deserialize)]
struct Page {
    /// The only server these prices hold for.
    address: String,
    #[cfg_attr(not(test), allow(dead_code))]
    source: String,
    #[cfg_attr(not(test), allow(dead_code))]
    date: String,
    models: Vec<Model>,
}

#[derive(Deserialize)]
struct Model {
    ids: Vec<String>,
    prefix: Option<String>,
    #[serde(flatten)]
    rates: Rates,
    /// The rates of a whole call whose prompt is over `over_tokens`.
    long: Option<Long>,
}

#[derive(Deserialize)]
struct Long {
    over_tokens: u64,
    #[serde(flatten)]
    rates: Rates,
}

/// US dollars per million tokens, which is millionths of a dollar per token.
#[derive(Deserialize)]
struct Rates {
    input: f64,
    output: f64,
    /// Without a price of its own, a cached token costs what any other does.
    cache_read: Option<f64>,
    cache_write: Option<f64>,
}

fn table() -> &'static Table {
    static TABLE: LazyLock<Table> = LazyLock::new(|| {
        // Part of the program, and read by the tests.
        serde_json::from_str(include_str!("prices.json")).expect("prices.json")
    });
    &TABLE
}

/// Millionths of a US dollar, rounded up. `None` when the price is not known.
pub fn cost_microusd(
    kind: ProviderKind,
    base_url: &Url,
    model: &str,
    usage: &Usage,
) -> Option<i64> {
    if is_free(kind, base_url, model) {
        return Some(0);
    }
    let page = table()
        .pages
        .iter()
        .find(|page| Url::parse(&page.address).is_ok_and(|u| u.origin() == base_url.origin()))?;
    // Only Anthropic speaks its own protocol.
    if (kind == ProviderKind::Anthropic) != (base_url.host_str() == Some("api.anthropic.com")) {
        return None;
    }
    // Gemini's model list puts this before each name.
    let model = model.strip_prefix("models/").unwrap_or(model);
    let price = page
        .models
        .iter()
        .find(|price| price.ids.iter().any(|id| id == model))
        .or_else(|| {
            page.models.iter().find(|price| {
                let prefix = price.prefix.as_deref();
                prefix.is_some_and(|prefix| model.starts_with(prefix))
            })
        })?;
    let prompt = usage
        .input
        .saturating_add(usage.cache_read)
        .saturating_add(usage.cache_write);
    let rates = match &price.long {
        Some(long) if prompt > long.over_tokens => &long.rates,
        _ => &price.rates,
    };
    Some(total(rates, usage))
}

/// A model that this computer runs itself.
fn is_free(kind: ProviderKind, base_url: &Url, model: &str) -> bool {
    let local = match base_url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    // Ollama also passes requests on to its paid cloud.
    local
        && kind == ProviderKind::OpenAiCompatible
        && base_url
            .port()
            .is_some_and(|port| LOCAL_PORTS.contains(&port))
        && !model.ends_with(":cloud")
        && !model.ends_with("-cloud")
}

fn total(rates: &Rates, usage: &Usage) -> i64 {
    // In millionths of a millionth of a dollar, so that whole numbers are exact.
    let part = |tokens: u64, rate: f64| u128::from(tokens) * (rate * 1e6).round() as u128;
    let sum = part(usage.input, rates.input)
        + part(usage.output, rates.output)
        + part(usage.cache_read, rates.cache_read.unwrap_or(rates.input))
        + part(usage.cache_write, rates.cache_write.unwrap_or(rates.input));
    i64::try_from(sum.div_ceil(1_000_000)).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: u64, output: u64, cache_read: u64, cache_write: u64) -> Usage {
        Usage {
            input,
            output,
            cache_read,
            cache_write,
            estimated: false,
        }
    }

    fn cost(kind: ProviderKind, address: &str, model: &str, usage: Usage) -> Option<i64> {
        cost_microusd(kind, &Url::parse(address).unwrap(), model, &usage)
    }

    fn claude(model: &str, usage: Usage) -> Option<i64> {
        let address = "https://api.anthropic.com/";
        cost(ProviderKind::Anthropic, address, model, usage)
    }

    fn compatible(address: &str, model: &str, usage: Usage) -> Option<i64> {
        cost(ProviderKind::OpenAiCompatible, address, model, usage)
    }

    #[test]
    fn cost_counts_each_kind_of_token() {
        // Claude Sonnet 5.6, US$ per million: input 2, output 10, cache read 0.10, write 2.50.
        // So in millionths of a dollar: 312 x 2 = 624, 89 x 10 = 890,
        // 4000 x 0.10 = 400 and 300 x 2.50 = 750, which is 2664.
        let got = claude("claude-sonnet-5-6", usage(312, 89, 4000, 300));
        assert_eq!(got, Some(2664));
    }

    #[test]
    fn a_long_prompt_costs_the_higher_price() {
        // Haiku 5.5: 0.10 up to 100,000 tokens of prompt, 0.50 above. Cached ones count.
        let at = claude("claude-haiku-5-5", usage(40_000, 0, 60_000, 0));
        assert_eq!(at, Some(4_000 + 600));
        let above = claude("claude-haiku-5-5", usage(40_001, 0, 60_000, 0));
        assert_eq!(above, Some(20_001 + 3_000));
    }

    #[test]
    fn an_unknown_model_has_no_cost() {
        let one = usage(1, 1, 0, 0);
        assert_eq!(claude("claude-unheard-of", one), None);
        // A longer name is another model, which may have another price.
        assert_eq!(claude("claude-opus-5-6-large", one), None);
        let openai = "https://api.openai.com/v1";
        assert_eq!(compatible(openai, "gpt-4o-2024-05-13", one), None);
        // A listed beginning covers its dated names.
        assert!(claude("claude-haiku-4-5-20251001", one).is_some());
        let gemini = "https://generativelanguage.googleapis.com/v1beta/openai";
        assert!(compatible(gemini, "models/gemini-3.8-flash", one).is_some());
    }

    #[test]
    fn a_custom_address_has_no_cost() {
        let one = usage(1, 1, 0, 0);
        for address in [
            "https://proxy.example.com/",
            "https://api.anthropic.com:8443/",
            "https://api.openai.com/v1",
        ] {
            let got = cost(ProviderKind::Anthropic, address, "claude-opus-5-6", one);
            assert_eq!(got, None, "{address}");
        }
        // Another local server, or a model that Ollama runs in its cloud: not known to be free.
        assert_eq!(compatible("http://localhost:4000/v1", "gpt-4o", one), None);
        let ollama = "http://localhost:11434/v1";
        assert_eq!(compatible(ollama, "gpt-oss:120b-cloud", one), None);
        assert_eq!(compatible(ollama, "glm:cloud", one), None);
    }

    #[test]
    fn a_local_provider_costs_zero() {
        let many = usage(1000, 1000, 0, 0);
        for address in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:1234/v1",
            "http://[::1]:11434/v1",
        ] {
            assert_eq!(compatible(address, "qwen3:4b", many), Some(0), "{address}");
        }
    }

    #[test]
    fn cost_is_rounded_up() {
        assert_eq!(claude("claude-sonnet-5-6", usage(0, 0, 1, 0)), Some(1));
        assert_eq!(claude("claude-sonnet-5-6", usage(0, 0, 11, 0)), Some(2));
    }

    #[test]
    fn large_counts_do_not_overflow() {
        let most = usage(u64::MAX, u64::MAX, u64::MAX, u64::MAX);
        assert_eq!(claude("claude-fable-5-2", most), Some(i64::MAX));
    }

    #[test]
    fn every_entry_has_a_source_and_date() {
        let pages = &table().pages;
        assert!(!pages.is_empty());
        for page in pages {
            assert!(page.source.starts_with("https://"), "{}", page.address);
            assert_eq!(page.date.len(), 10, "{}", page.source);
            for model in &page.models {
                assert!(!model.ids.is_empty() || model.prefix.is_some());
                assert!(model.rates.input > 0.0 && model.rates.output > 0.0);
            }
        }
    }
}
