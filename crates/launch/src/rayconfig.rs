//! What Raycast writes out of its settings (`.rayconfig`): of its second
//! version, with a password or without one, and of its first without one.
//! As Switchblade reads them (`import_rayconfig.blood`).

use crate::snippets::Snippet;
use aes_gcm::aead::consts::{U12, U16};
use aes_gcm::aead::{Aead, KeyInit, Nonce};
use aes_gcm::aes::Aes256;
use aes_gcm::AesGcm;
use gevrek_model::settings::LauncherLink;
use serde_json::Value;

/// None is larger once it is unpacked.
const LONGEST: usize = 32 << 20;
const LONGEST_HEAD: usize = 1 << 20;
const MAGIC: &[u8] = b"RAYCFG3\n";

const BROKEN: &str = "It is no .rayconfig file, or a broken one";
const OTHER: &str = "It is of a kind that is not known here: Raycast's own \
                     \u{201c}Export Snippets\u{201d} writes one that is";
pub const ASKS: &str = "It has a password: type it after the file's name";

/// The snippets of one, and the pages it opens by a word.
pub fn read(bytes: &[u8], password: &str) -> Result<(Vec<Snippet>, Vec<LauncherLink>), String> {
    let all = opened(bytes, password)?;
    Ok((snippets(&all), links(&all)))
}

/// Raycast's quicklinks, as links of the launcher's. What they open that is
/// no address (a folder, a program) is left out.
pub(crate) fn links(all: &Value) -> Vec<LauncherLink> {
    let list = [
        all,
        &all["quicklinks"],
        &all["builtin_package_quicklinks"],
        &all["builtin_package_quickLinks"],
    ]
    .into_iter()
    .find_map(|one| {
        let list = one.as_array().or(one["quicklinks"].as_array())?;
        list.iter()
            .any(|one| one["link"].is_string())
            .then_some(list)
    });
    let mut found: Vec<LauncherLink> = Vec::new();
    for one in list.into_iter().flatten() {
        let text = |name: &str| one[name].as_str().unwrap_or("").trim().to_string();
        let name = text("name");
        // The word it is found by: its alias, else its name in one piece.
        let word = [text("alias"), name.clone()]
            .into_iter()
            .find(|word| !word.is_empty());
        let word = word.unwrap_or_default().to_lowercase();
        let word = word.split_whitespace().collect::<Vec<_>>().join("-");
        let link = LauncherLink {
            keyword: word,
            name,
            address: with_query(&text("link")),
        };
        if link.is_address() && !link.keyword.is_empty() {
            found.push(link);
        }
    }
    found
}

/// Where Raycast puts what is typed (`{Query}`, `{argument name="q"}`) is
/// gevrek's `{query}`.
fn with_query(address: &str) -> String {
    let mut out = String::new();
    let mut rest = address;
    while let Some((before, after)) = rest.split_once('{') {
        let Some((inside, behind)) = after.split_once('}') else {
            break;
        };
        out.push_str(before);
        let word = inside.split([' ', '|']).next().unwrap_or("").to_lowercase();
        match word.as_str() {
            "query" | "argument" => out.push_str("{query}"),
            _ => out.push_str(&format!("{{{inside}}}")),
        }
        rest = behind;
    }
    out + rest
}

fn snippets(all: &Value) -> Vec<Snippet> {
    // (The second version: `snippets`, a list or with a list of that name
    // in it; the first: under the name of a package.)
    let list = [all, &all["snippets"], &all["builtin_package_snippets"]]
        .into_iter()
        .find_map(|one| one.as_array().or(one["snippets"].as_array()));
    let of = |one: &Value, names: [&str; 2]| {
        let found = names.iter().find_map(|name| one[*name].as_str());
        found.unwrap_or("").to_string()
    };
    list.into_iter()
        .flatten()
        .map(|one| Snippet {
            keyword: of(one, ["keyword", "alias"]).trim().to_string(),
            name: of(one, ["name", "title"]),
            text: of(one, ["text", "content"]),
        })
        .filter(|one| !one.text.is_empty())
        .collect()
}

fn opened(bytes: &[u8], password: &str) -> Result<Value, String> {
    if let Some(rest) = bytes.strip_prefix(MAGIC) {
        let (length, rest) = rest.split_first_chunk().ok_or(BROKEN)?;
        let length = u32::from_le_bytes(*length) as usize;
        if length > LONGEST_HEAD || length >= rest.len() {
            return Err(BROKEN.to_string());
        }
        let (head, data) = rest.split_at(length);
        let head = json(&unpacked(head)?)?;
        if head["schemaVersion"] != 3 {
            return Err(OTHER.to_string());
        }
        let data = match &head["encryption"] {
            Value::Null => data.to_vec(),
            by => unlocked(data, by, password)?,
        };
        return json(&unpacked(&data)?);
    }
    let looks_plain = |bytes: &[u8]| {
        let first = bytes.iter().find(|one| !one.is_ascii_whitespace());
        matches!(first, Some(b'{' | b'['))
    };
    if !bytes.starts_with(&[0x1f, 0x8b]) && !looks_plain(bytes) {
        // (The first version's with a password are so as well.)
        return Err(OTHER.to_string());
    }
    let whole = json(&unpacked(bytes)?)?;
    // Packed in hex within a JSON, by some versions in between.
    let (Some(data), version) = (whole["data"].as_str(), &whole["schemaVersion"]) else {
        return Ok(whole);
    };
    if version.is_null() {
        return Ok(whole);
    }
    if *version != 1 && *version != 2 {
        return Err(OTHER.to_string());
    }
    let mut data = of_hex(data).ok_or(BROKEN)?;
    if !whole["encryption"].is_null() {
        let by = &whole["encryption"];
        data.extend(by["authTag"].as_str().and_then(of_hex).ok_or(BROKEN)?);
        data = unlocked(&data, by, password)?;
    }
    json(&unpacked(&data)?)
}

fn json(bytes: &[u8]) -> Result<Value, String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    serde_json::from_slice(bytes).map_err(|_| BROKEN.to_string())
}

/// The key is made of the password by scrypt; the seal stands at the end.
fn unlocked(data: &[u8], by: &Value, password: &str) -> Result<Vec<u8>, String> {
    if password.is_empty() {
        return Err(ASKS.to_string());
    }
    let of = |name: &str| by[name].as_str().and_then(of_hex).ok_or(BROKEN);
    let (iv, salt) = (of("iv")?, of("salt")?);
    let mut key = [0; 32];
    let cost = scrypt::Params::new(14, 8, 1).map_err(|error| error.to_string())?;
    scrypt::scrypt(password.as_bytes(), &salt, &cost, &mut key)
        .map_err(|error| error.to_string())?;
    let opened = match iv.len() {
        12 => {
            let with = AesGcm::<Aes256, U12>::new(&key.into());
            let iv = Nonce::<AesGcm<Aes256, U12>>::try_from(&iv[..]).map_err(|_| BROKEN)?;
            with.decrypt(&iv, data)
        }
        16 => {
            let with = AesGcm::<Aes256, U16>::new(&key.into());
            let iv = Nonce::<AesGcm<Aes256, U16>>::try_from(&iv[..]).map_err(|_| BROKEN)?;
            with.decrypt(&iv, data)
        }
        _ => return Err(BROKEN.to_string()),
    };
    opened.map_err(|_| "The password is another one".to_string())
}

fn of_hex(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() || !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    let pairs = (0..text.len()).step_by(2);
    pairs
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// What is packed by gzip, unpacked; else as it is.
fn unpacked(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return Ok(bytes.to_vec());
    }
    let inner = || {
        let flags = *bytes.get(3)?;
        let mut at = 10;
        if flags & 4 != 0 {
            at += 2 + u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?) as usize;
        }
        // (A name, and a remark: each up to a zero.)
        for flag in [8, 16] {
            if flags & flag != 0 {
                at += bytes.get(at..)?.iter().position(|one| *one == 0)? + 1;
            }
        }
        if flags & 2 != 0 {
            at += 2;
        }
        let data = bytes.get(at..)?;
        miniz_oxide::inflate::decompress_to_vec_with_limit(data, LONGEST).ok()
    };
    inner().ok_or(BROKEN.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG_IV: &str =
        "524159434647330a840000001f8b08000000000000133dc84b0ac2301405d0bddc7108f9ff16e2fc\
        2579c182d6d214414af72e387078ce89d9eefca41bef7379ad285680b6ed4f18a9add4524180d7b6\
        7fb6e3f72796370a94d2da186b9df33e841853ca99a8d6d67a671e0302931e070ac660eebdb55a89\
        724e29c610bc77ce5a63b4560ad7f505e48d88aa8c0000003c326aa46f85d8e5a4f6a16cdf514839\
        d3f8154f9fbc39a2fdce63bcc22761750414598e1f995d7008868590fce7a859f8995b53e54d9525\
        81bac20ee5b64a1d72cc80711a2576977108db0de10b41a062fef597c50b5a5c827dfdb3f7c1e783\
        84278ecfb95911e5f12557673caf090e33325c6fd329cc126f4fdef45bf6ff61ccecec52f8009bcd\
        19a6d805db3d5a0b1827a86a608491c646053f52a9c85e97656a2462978e8731fee4a2afc17819c2\
        8071e8fcfa95b9142aab7a396cde035a43ceff0b807d39c9c3e34f62f60a55f6a0c4545ed005590c\
        b7309a6a631266ccfd2663578aec287b7a77ec13f942766537337121f3bc7ec2eae622b65fc9cd2c\
        0cae2c36de5622bf5b7329462ae067770be326cb05ea06fb55834cbaedfdc9153246288e0231200c\
        59bcb6467ac8ed42f559dfa30a02e319600c765a5f80e915bf8fc681f2a40e6b2ffa8fe6e4d9996c\
        f3c0ac77b3277854021edb60cb9d85af3cffe64d37fa9d52edc7";
    const SHORT_IV: &str =
        "524159434647330a710000001f8b080000000000001375ca4b0ac2300006e1bbfceb10268dcf1cc4\
        7d1a2316b486a6144ae8dd0517eeba9c8f69aae999dff196a73a7c46056f144bf9a73aebbc751619\
        e5314d6b997fde342c0ac2d1e13970e4c4990b57223d494635be6605ed0cdcc93c006ddb178331f0\
        5a840000006d7920a4569559e7ebc8c905e898f4ad7197eb52e1af39e652bee0bbae4bb628a0b197\
        d349ce1582def259baeef93d930c1c5c7276c74dac8bd719d07f1e33b4fe63a6bbcfdde0c7da0b54\
        53eaa8c978ba3c4d2bf27ada22b76e6352295899";
    const ENVELOPE: &str =
        "1f8b08000000000000131dcf414e44310800d0bbb09e05d042e93f87710f85aa898e66e66b628c77\
        37f1dde0fdc07d3dd79b3fd6edfef27e85832f907e3a1c503d86866cf7346bdaa57136b36a912326\
        0eabde158dd5a5742c6e9365510f9a4a213a64faee34cc97cc4e99a17b8eb60c299a65a407692906\
        f9cc929235c998a68a536f52443b5771f290d672b0e71cab3c6a6d49de5b56ee88591d2e50d775fb\
        fe38ff033ff0f20507b847ac9559b5372211736bbd8ba88e6136275ce0eeaf271c8088848c0d3b0a\
        2a0e349ce818b830b170c305fcf37c7ef02738c04a597dec2e1a56a6bce712f6d843589b05fcfefe\
        01f952655a53010000";

    #[test]
    fn one_with_a_password_is_opened_by_it_alone() {
        let file = of_hex(LONG_IV).unwrap();
        assert_eq!(read(&file, ""), Err(ASKS.to_string()));
        assert!(read(&file, "wrong").unwrap_err().contains("another"));
        let found = read(&file, "correct-horse-99").unwrap().0;
        assert!(!found.is_empty() && found.iter().all(|one| !one.text.is_empty()));
        let found = read(&of_hex(SHORT_IV).unwrap(), "passphrase-12").unwrap().0;
        assert_eq!(found[0].keyword, ";yo");
        let found = read(&of_hex(ENVELOPE).unwrap(), "envelope-pass").unwrap().0;
        assert_eq!(found[0].keyword, ";v2");
        let mut broken = file.clone();
        *broken.last_mut().unwrap() ^= 1;
        assert!(read(&broken, "correct-horse-99").is_err());
    }

    #[test]
    fn a_quicklink_has_its_words_where_gevrek_puts_them() {
        let all = serde_json::json!([
            {"name": "Search the Docs", "link": "https://e.org/?q={Query}&x={argument name=\"a b\"}"},
            {"name": "Maps", "alias": "m", "link": "https://maps.example/{query}"},
            {"name": "Braces", "link": "https://e.org/{id}/{"},
            {"name": "Home", "link": "~/Documents"},
            {"name": "Disk", "link": "file:///C:/"},
            {"link": "https://no.name"},
        ]);
        let found: Vec<_> = links(&all)
            .into_iter()
            .map(|one| (one.keyword, one.address))
            .collect();
        let expected = [
            ("search-the-docs", "https://e.org/?q={query}&x={query}"),
            ("m", "https://maps.example/{query}"),
            ("braces", "https://e.org/{id}/{"),
        ];
        let expected = expected.map(|(word, to)| (word.to_string(), to.to_string()));
        assert_eq!(found, expected);
    }

    #[test]
    fn those_without_one_are_read_and_others_are_told() {
        let head = br#"{"schemaVersion":3}"#;
        let body = br#"{"snippets":{"snippets":[{"title":"Hi","keyword":";hi","text":"Hello"}]},
            "quicklinks":{"quicklinks":[{"name":"Docs","link":"https://example.com"}]}}"#;
        let mut file = MAGIC.to_vec();
        file.extend((head.len() as u32).to_le_bytes());
        file.extend(head);
        file.extend(body);
        let (found, links) = read(&file, "").unwrap();
        let link = |word: &str, name: &str, address: &str| LauncherLink {
            keyword: word.to_string(),
            name: name.to_string(),
            address: address.to_string(),
        };
        assert_eq!(links, [link("docs", "Docs", "https://example.com")]);
        assert_eq!(found.len(), 1);
        assert_eq!((&*found[0].name, &*found[0].keyword), ("Hi", ";hi"));
        // The first version's, packed.
        let first = br#"{"builtin_package_snippets":{"snippets":[{"name":"Sig","alias":";sig","text":"Best,"}]}}"#;
        let mut packed = vec![0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 3];
        packed.extend(b"backup.json\0");
        packed.extend(miniz_oxide::deflate::compress_to_vec(first, 6));
        packed.extend([0; 8]);
        assert_eq!(read(&packed, "").unwrap().0[0].keyword, ";sig");
        for none in [
            &b"Salted__12345678"[..],
            b"",
            b"RAYCFG3\n",
            &file[..14],
            b"{",
        ] {
            assert!(read(none, "").is_err());
        }
    }
}
