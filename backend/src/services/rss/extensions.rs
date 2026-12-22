use std::collections::HashMap;

use url::Url;

#[derive(Debug, Clone)]
pub(super) struct ChaptersMeta {
    pub(super) url: String,
    pub(super) media_type: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct TranscriptMeta {
    pub(super) url: String,
    pub(super) media_type: Option<String>,
    pub(super) language: Option<String>,
}

/// Extracts Podcasting 2.0 `<podcast:chapters>` elements keyed by item guid/id.
pub(super) fn extract_chapters_map(bytes: &[u8]) -> HashMap<String, ChaptersMeta> {
    use quick_xml::Reader;
    use quick_xml::events::Event;

    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut map = HashMap::new();
    let mut in_item = false;
    let mut guid: Option<String> = None;
    let mut capture_guid = false;
    let mut candidate: Option<ChaptersMeta> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => break,
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                b"item" | b"entry" => {
                    in_item = true;
                    guid = None;
                    candidate = None;
                }
                b"guid" | b"id" if in_item => capture_guid = true,
                b"chapters" if in_item => candidate = chapters_meta(&e, reader.decoder()),
                _ => {}
            },
            Ok(Event::Empty(e)) => {
                if in_item
                    && e.local_name().as_ref() == b"chapters"
                    && let Some(meta) = chapters_meta(&e, reader.decoder())
                {
                    candidate = Some(meta);
                }
            }
            Ok(Event::Text(e)) if capture_guid => {
                if let Ok(text) = e.unescape() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        guid.get_or_insert_with(String::new).push_str(trimmed);
                    }
                }
            }
            Ok(Event::CData(e)) if capture_guid => {
                let raw = e.into_inner();
                let text = String::from_utf8_lossy(&raw);
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    guid.get_or_insert_with(String::new).push_str(trimmed);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"guid" | b"id" => capture_guid = false,
                b"item" | b"entry" => {
                    in_item = false;
                    capture_guid = false;
                    if let Some(key) = guid.take()
                        && !key.trim().is_empty()
                        && let Some(meta) = candidate.take()
                    {
                        map.insert(key.trim().to_string(), meta);
                    }
                    candidate = None;
                }
                _ => {}
            },
            _ => {}
        }
        buf.clear();
    }
    map
}

fn chapters_meta(e: &quick_xml::events::BytesStart<'_>, decoder: quick_xml::Decoder) -> Option<ChaptersMeta> {
    let mut url = None;
    let mut media_type = None;
    for attr in e.attributes().flatten() {
        let Ok(value) = attr.decode_and_unescape_value(decoder) else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match attr.key.local_name().as_ref() {
            b"url" => url = Some(value.to_string()),
            b"type" => media_type = Some(value.to_string()),
            _ => {}
        }
    }
    let url = url?;
    if Url::parse(&url).is_err() {
        return None;
    }
    Some(ChaptersMeta { url, media_type })
}

/// Extracts Podcasting 2.0 `<podcast:transcript>` elements keyed by the item's `<guid>`/`<id>`.
///
/// `feed-rs` does not expose the podcast namespace, so this runs a lightweight XML pass over the
/// same bytes. Items without a guid are skipped because they cannot be matched reliably.
pub(super) fn extract_transcript_map(bytes: &[u8]) -> HashMap<String, TranscriptMeta> {
    use quick_xml::Reader;
    use quick_xml::events::Event;

    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut map = HashMap::new();

    let mut in_item = false;
    let mut guid: Option<String> = None;
    let mut capture_guid = false;
    let mut candidates: Vec<TranscriptMeta> = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => break,
            Ok(Event::Start(e)) => {
                let name = e.local_name();
                match name.as_ref() {
                    b"item" | b"entry" => {
                        in_item = true;
                        guid = None;
                        candidates.clear();
                    }
                    b"guid" | b"id" if in_item => capture_guid = true,
                    b"transcript" if in_item => {
                        if let Some(meta) = transcript_meta(&e, reader.decoder()) {
                            candidates.push(meta);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                if in_item
                    && e.local_name().as_ref() == b"transcript"
                    && let Some(meta) = transcript_meta(&e, reader.decoder())
                {
                    candidates.push(meta);
                }
            }
            Ok(Event::Text(e)) if capture_guid => {
                if let Ok(text) = e.unescape() {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        guid.get_or_insert_with(String::new).push_str(trimmed);
                    }
                }
            }
            Ok(Event::CData(e)) if capture_guid => {
                let raw = e.into_inner();
                let text = String::from_utf8_lossy(&raw);
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    guid.get_or_insert_with(String::new).push_str(trimmed);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"guid" | b"id" => capture_guid = false,
                b"item" | b"entry" => {
                    in_item = false;
                    capture_guid = false;
                    if let Some(key) = guid.take() {
                        let key = key.trim().to_string();
                        if !key.is_empty()
                            && let Some(meta) = pick_transcript(std::mem::take(&mut candidates))
                        {
                            map.insert(key, meta);
                        }
                    }
                    candidates.clear();
                }
                _ => {}
            },
            _ => {}
        }
        buf.clear();
    }

    map
}

fn transcript_meta(e: &quick_xml::events::BytesStart<'_>, decoder: quick_xml::Decoder) -> Option<TranscriptMeta> {
    let mut url = None;
    let mut media_type = None;
    let mut language = None;
    for attr in e.attributes().flatten() {
        let Ok(value) = attr.decode_and_unescape_value(decoder) else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match attr.key.local_name().as_ref() {
            b"url" => url = Some(value.to_string()),
            b"type" => media_type = Some(value.to_string()),
            b"language" => language = Some(value.to_string()),
            _ => {}
        }
    }
    let url = url?;
    if Url::parse(&url).is_err() {
        return None;
    }
    Some(TranscriptMeta {
        url,
        media_type,
        language,
    })
}

fn pick_transcript(candidates: Vec<TranscriptMeta>) -> Option<TranscriptMeta> {
    let score = |meta: &TranscriptMeta| -> u8 {
        let raw = meta.media_type.clone().unwrap_or_default().to_ascii_lowercase();
        let hint = raw.split(';').next().unwrap_or("").trim();
        match hint {
            "application/json" => 0,
            "text/vtt" => 1,
            "application/x-subrip" | "application/srt" | "text/srt" => 2,
            "text/plain" => 3,
            "" => 4,
            _ => 8,
        }
    };
    candidates.into_iter().min_by_key(|meta| score(meta))
}
