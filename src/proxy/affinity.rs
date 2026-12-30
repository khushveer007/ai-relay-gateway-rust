//! Extract only the identifiers needed to route Responses continuations.
use crate::crypto::sha256_hex;
use serde::de::{IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::borrow::Cow;
use std::collections::VecDeque;

pub(super) const MAX_CONTEXT_IDS: usize = 256;
const MAX_ID_LENGTH: usize = 512;

#[derive(Default)]
struct Items<'a> {
    text: Option<Cow<'a, str>>,
    ids: VecDeque<String>,
}

impl Items<'_> {
    fn push(&mut self, token: String) {
        if self.ids.len() == MAX_CONTEXT_IDS {
            self.ids.pop_front();
        }
        self.ids.push_back(token);
    }
    fn id(&mut self, kind: &str, value: Option<&str>) {
        if let Some(id) = value.filter(|s| !s.is_empty() && s.len() <= MAX_ID_LENGTH) {
            self.push(format!("{kind}:{id}"));
        }
    }
    fn extend(&mut self, other: Self) {
        for id in other.ids {
            self.push(id);
        }
    }
}

// Borrow unescaped strings and discard unrelated fields, including image and tool payloads.
impl<'de: 'a, 'a> Deserialize<'de> for Items<'a> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(ItemVisitor)
    }
}
struct ItemVisitor;
impl<'de> Visitor<'de> for ItemVisitor {
    type Value = Items<'de>;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a Responses item or content part")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
        let mut items = Items::default();
        let (mut kind, mut id, mut call_id, mut data) = (None, None, None, None);
        while let Some(field) = map.next_key::<String>()? {
            match field.as_str() {
                "id" => id = map.next_value::<Items>()?.text,
                "call_id" => call_id = map.next_value::<Items>()?.text,
                "type" => kind = map.next_value::<Items>()?.text,
                "encrypted_content" => {
                    if let Some(value) = map.next_value::<Items>()?.text {
                        items.push(format!("encrypted_sha256:{}", sha256_hex(&value)));
                    }
                }
                "data" => {
                    let mut child = map.next_value::<Items>()?;
                    data = child.text.take();
                    items.extend(child);
                }
                "content" | "output" | "parts" | "items" | "part" | "item" => items.extend(map.next_value()?),
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        if kind.as_deref() == Some("encrypted_content") {
            if let Some(value) = data {
                items.push(format!("encrypted_sha256:{}", sha256_hex(&value)));
            }
        }
        if !items.ids.is_empty() || matches!(kind.as_deref(), Some("agent_message" | "item_reference")) {
            items.id("item_id", id.as_deref());
            items.id("call_id", call_id.as_deref());
        }
        Ok(items)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut items = Items::default();
        while let Some(child) = seq.next_element()? {
            items.extend(child);
        }
        Ok(items)
    }
    fn visit_borrowed_str<E>(self, value: &'de str) -> Result<Self::Value, E> {
        Ok(Items { text: (!value.is_empty()).then_some(Cow::Borrowed(value)), ..Default::default() })
    }
    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
        Ok(Items { text: (!value.is_empty()).then(|| Cow::Owned(value.to_owned())), ..Default::default() })
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(Items::default())
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok(Items::default())
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok(Items::default())
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok(Items::default())
    }
    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(Items::default())
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Request<'a> {
    #[serde(borrow)]
    previous_response_id: Items<'a>,
    #[serde(borrow)]
    input: Items<'a>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Response<'a> {
    #[serde(borrow)]
    id: Items<'a>,
    #[serde(borrow)]
    output: Items<'a>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Event<'a> {
    #[serde(borrow)]
    response: Option<Response<'a>>,
    #[serde(borrow)]
    item: Items<'a>,
    #[serde(borrow)]
    part: Items<'a>,
}

pub(super) fn request_ids(body: &[u8]) -> Vec<String> {
    let Ok(Request { previous_response_id, mut input }) = serde_json::from_slice(body) else { return Vec::new() };
    input.id("response_id", previous_response_id.text.as_deref());
    input.ids.into()
}

pub(super) fn response_ids(body: &[u8]) -> Vec<String> {
    let Ok(Response { id, mut output }) = serde_json::from_slice(body) else { return Vec::new() };
    output.id("response_id", id.text.as_deref());
    output.ids.into()
}

pub(super) fn event_ids(data: &str) -> Vec<String> {
    let Ok(Event { response, mut item, part }) = serde_json::from_str(data) else { return Vec::new() };
    item.extend(part);
    if let Some(response) = response {
        item.extend(response.output);
        item.id("response_id", response.id.text.as_deref());
    }
    item.ids.into()
}
