use std::collections::HashMap;

use super::{Funding, LiveItem, Person, Soundbite, ValueInfo, ValueRecipient};

#[derive(Default)]
pub(super) struct Podcast2Meta {
    pub(super) persons: Vec<Person>,
    pub(super) funding: Vec<Funding>,
    pub(super) value: Option<ValueInfo>,
    pub(super) live_items: Vec<LiveItem>,
    pub(super) entry_persons: HashMap<String, Vec<Person>>,
    pub(super) entry_soundbites: HashMap<String, Vec<Soundbite>>,
}

pub(super) fn extract_podcast2_meta(bytes: &[u8]) -> Podcast2Meta {
    use quick_xml::Reader;
    use quick_xml::events::{BytesStart, Event};

    fn attrs(e: &BytesStart<'_>, decoder: quick_xml::Decoder) -> HashMap<String, String> {
        let mut map = HashMap::new();
        for attr in e.attributes().flatten() {
            let Ok(value) = attr.decode_and_unescape_value(decoder) else {
                continue;
            };
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            let key = String::from_utf8_lossy(attr.key.local_name().as_ref()).into_owned();
            map.insert(key, value.to_string());
        }
        map
    }

    fn attr_num(map: &HashMap<String, String>, keys: &[&str]) -> Option<f64> {
        keys.iter()
            .find_map(|key| map.get(*key).and_then(|value| value.parse::<f64>().ok()))
    }

    fn person_from(map: &HashMap<String, String>) -> Person {
        Person {
            name: map.get("name").cloned().unwrap_or_default(),
            role: map.get("role").cloned(),
            group: map.get("group").cloned(),
            img: map.get("img").cloned(),
            href: map.get("href").cloned(),
        }
    }

    fn soundbite_from(map: &HashMap<String, String>) -> Soundbite {
        Soundbite {
            start_time: attr_num(map, &["startTime", "start-time", "start_time", "start"]).unwrap_or(-1.0),
            duration: attr_num(map, &["duration"]).unwrap_or(0.0),
            title: map.get("title").cloned(),
        }
    }

    fn recipient_from(map: &HashMap<String, String>) -> ValueRecipient {
        ValueRecipient {
            name: map.get("name").cloned(),
            recipient_type: map.get("type").cloned(),
            address: map.get("address").cloned(),
            split: map.get("split").and_then(|value| value.parse::<i64>().ok()),
            custom_key: map.get("customKey").or_else(|| map.get("custom-key")).cloned(),
            custom_value: map.get("customValue").or_else(|| map.get("custom-value")).cloned(),
        }
    }

    fn value_from(map: &HashMap<String, String>) -> ValueInfo {
        ValueInfo {
            value_type: map.get("type").cloned(),
            method: map.get("method").cloned(),
            suggested: map.get("suggested").cloned(),
            recipients: Vec::new(),
        }
    }

    let mut reader = Reader::from_reader(bytes);
    let mut buf = Vec::new();
    let mut meta = Podcast2Meta::default();

    let mut in_item = false;
    let mut in_live = false;
    let mut in_value = false;
    let mut capture_guid = false;
    let mut guid_buf = String::new();
    let mut item_persons: Vec<Person> = Vec::new();
    let mut item_soundbites: Vec<Soundbite> = Vec::new();
    let mut pending_person: Option<Person> = None;
    let mut person_text = String::new();
    let mut pending_soundbite: Option<Soundbite> = None;
    let mut soundbite_text = String::new();
    let mut pending_funding: Option<Funding> = None;
    let mut funding_text = String::new();
    let mut live_builder: Option<LiveItem> = None;
    let mut live_field: Option<&'static str> = None;
    let mut live_text = String::new();
    let mut value_builder: Option<ValueInfo> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => break,
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                let name = local.as_ref();
                let map = attrs(&e, reader.decoder());
                match name {
                    b"item" if !in_live => {
                        in_item = true;
                        guid_buf.clear();
                        item_persons.clear();
                        item_soundbites.clear();
                    }
                    b"liveItem" => {
                        in_live = true;
                        live_field = None;
                        live_builder = Some(LiveItem {
                            status: map.get("status").cloned(),
                            start: map.get("start").cloned(),
                            end: map.get("end").cloned(),
                            content_link: map.get("url").cloned().or_else(|| map.get("href").cloned()),
                            ..LiveItem::default()
                        });
                    }
                    b"guid" if in_live => {
                        live_field = Some("guid");
                        live_text.clear();
                    }
                    b"title" if in_live => {
                        live_field = Some("title");
                        live_text.clear();
                    }
                    b"description" if in_live => {
                        live_field = Some("description");
                        live_text.clear();
                    }
                    b"link" if in_live => {
                        live_field = Some("link");
                        live_text.clear();
                    }
                    b"enclosure" | b"content" if in_live => {
                        if let Some(live) = live_builder.as_mut()
                            && live.content_link.is_none()
                        {
                            live.content_link = map.get("url").cloned().or_else(|| map.get("href").cloned());
                        }
                    }
                    b"image" if in_live => {
                        if let Some(live) = live_builder.as_mut()
                            && live.image.is_none()
                        {
                            live.image = map.get("href").cloned().or_else(|| map.get("url").cloned());
                        }
                    }
                    b"person" if !in_live => {
                        pending_person = Some(person_from(&map));
                        person_text.clear();
                    }
                    b"funding" if !in_item && !in_live && !in_value => {
                        if let Some(url) = map.get("url").cloned() {
                            pending_funding = Some(Funding {
                                url,
                                message: map.get("message").cloned(),
                            });
                            funding_text.clear();
                        }
                    }
                    b"value" if !in_item && !in_live => {
                        in_value = true;
                        value_builder = Some(value_from(&map));
                    }
                    b"valueRecipient" if in_value => {
                        if let Some(value) = value_builder.as_mut() {
                            value.recipients.push(recipient_from(&map));
                        }
                    }
                    b"soundbite" if in_item && !in_live => {
                        pending_soundbite = Some(soundbite_from(&map));
                        soundbite_text.clear();
                    }
                    b"guid" if in_item && !in_live => {
                        capture_guid = true;
                        guid_buf.clear();
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let local = e.local_name();
                let name = local.as_ref();
                let map = attrs(&e, reader.decoder());
                match name {
                    b"liveItem" => {
                        let live = LiveItem {
                            status: map.get("status").cloned(),
                            start: map.get("start").cloned(),
                            end: map.get("end").cloned(),
                            content_link: map.get("url").cloned().or_else(|| map.get("href").cloned()),
                            ..LiveItem::default()
                        };
                        if !live.guid.is_empty() || live.title.is_some() || live.status.is_some() {
                            meta.live_items.push(live);
                        }
                    }
                    b"person" if !in_live => {
                        let person = person_from(&map);
                        if !person.name.is_empty() {
                            if in_item {
                                item_persons.push(person);
                            } else {
                                meta.persons.push(person);
                            }
                        }
                    }
                    b"funding" if !in_item && !in_live && !in_value => {
                        if let Some(url) = map.get("url").cloned() {
                            meta.funding.push(Funding {
                                url,
                                message: map.get("message").cloned(),
                            });
                        }
                    }
                    b"value" if !in_item && !in_live => {
                        let value = value_from(&map);
                        meta.value = Some(value);
                    }
                    b"valueRecipient" if in_value => {
                        if let Some(value) = value_builder.as_mut() {
                            value.recipients.push(recipient_from(&map));
                        }
                    }
                    b"soundbite" if in_item && !in_live => {
                        let mut bite = soundbite_from(&map);
                        if bite.title.is_none() {
                            bite.title = map.get("title").cloned();
                        }
                        if bite.start_time >= 0.0 {
                            item_soundbites.push(bite);
                        }
                    }
                    b"enclosure" | b"content" if in_live => {
                        if let Some(live) = live_builder.as_mut()
                            && live.content_link.is_none()
                        {
                            live.content_link = map.get("url").cloned().or_else(|| map.get("href").cloned());
                        }
                    }
                    b"image" if in_live => {
                        if let Some(live) = live_builder.as_mut()
                            && live.image.is_none()
                        {
                            live.image = map.get("href").cloned().or_else(|| map.get("url").cloned());
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(e)) => {
                let Ok(text) = e.unescape() else {
                    buf.clear();
                    continue;
                };
                let text = text.into_owned();
                if capture_guid {
                    guid_buf.push_str(&text);
                }
                if pending_person.is_some() {
                    person_text.push_str(&text);
                }
                if pending_soundbite.is_some() {
                    soundbite_text.push_str(&text);
                }
                if pending_funding.is_some() {
                    funding_text.push_str(&text);
                }
                if live_field.is_some() {
                    live_text.push_str(&text);
                }
            }
            Ok(Event::CData(e)) => {
                let text = String::from_utf8_lossy(&e.into_inner()).into_owned();
                if capture_guid {
                    guid_buf.push_str(&text);
                }
                if pending_person.is_some() {
                    person_text.push_str(&text);
                }
                if pending_soundbite.is_some() {
                    soundbite_text.push_str(&text);
                }
                if pending_funding.is_some() {
                    funding_text.push_str(&text);
                }
                if live_field.is_some() {
                    live_text.push_str(&text);
                }
            }
            Ok(Event::End(e)) => {
                let local = e.local_name();
                match local.as_ref() {
                    b"item" if in_item && !in_live => {
                        in_item = false;
                        capture_guid = false;
                        let key = guid_buf.trim().to_string();
                        if !key.is_empty() {
                            if !item_persons.is_empty() {
                                meta.entry_persons
                                    .insert(key.clone(), std::mem::take(&mut item_persons));
                            }
                            if !item_soundbites.is_empty() {
                                meta.entry_soundbites.insert(key, std::mem::take(&mut item_soundbites));
                            }
                        }
                        item_persons.clear();
                        item_soundbites.clear();
                    }
                    b"liveItem" if in_live => {
                        in_live = false;
                        live_field = None;
                        live_text.clear();
                        if let Some(live) = live_builder.take()
                            && (!live.guid.trim().is_empty() || live.title.is_some() || live.status.is_some())
                        {
                            meta.live_items.push(live);
                        }
                    }
                    b"guid" | b"id" if in_item && !in_live => {
                        capture_guid = false;
                    }
                    b"guid" | b"title" | b"description" | b"link" if in_live => {
                        if let Some(live) = live_builder.as_mut() {
                            let value = live_text.trim().to_string();
                            match live_field {
                                Some("guid") => live.guid = value,
                                Some("title") => live.title = Some(value).filter(|v| !v.is_empty()),
                                Some("description") => {
                                    live.description = Some(value).filter(|v| !v.is_empty());
                                }
                                Some("link") if live.content_link.is_none() && !value.is_empty() => {
                                    live.content_link = Some(value);
                                }
                                _ => {}
                            }
                        }
                        live_field = None;
                        live_text.clear();
                    }
                    b"person" => {
                        if let Some(mut person) = pending_person.take() {
                            let text = person_text.trim();
                            if person.name.is_empty() {
                                person.name = text.to_string();
                            }
                            if !person.name.is_empty() {
                                if in_item && !in_live {
                                    item_persons.push(person);
                                } else if !in_live {
                                    meta.persons.push(person);
                                }
                            }
                        }
                        person_text.clear();
                    }
                    b"soundbite" if in_item && !in_live => {
                        if let Some(mut bite) = pending_soundbite.take() {
                            let text = soundbite_text.trim();
                            if bite.title.is_none() && !text.is_empty() {
                                bite.title = Some(text.to_string());
                            }
                            if bite.start_time >= 0.0 {
                                item_soundbites.push(bite);
                            }
                        }
                        soundbite_text.clear();
                    }
                    b"funding" => {
                        if let Some(mut funding) = pending_funding.take() {
                            let text = funding_text.trim();
                            if funding.message.is_none() && !text.is_empty() {
                                funding.message = Some(text.to_string());
                            }
                            meta.funding.push(funding);
                        }
                        funding_text.clear();
                    }
                    b"value" if in_value => {
                        in_value = false;
                        if let Some(value) = value_builder.take() {
                            meta.value = Some(value);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        buf.clear();
    }

    meta
}
