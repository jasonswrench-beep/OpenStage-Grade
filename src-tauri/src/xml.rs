// SPDX-License-Identifier: Apache-2.0
//! Reading the XML inside Word and Excel files. The library reports each character written in code (&amp;, &#8217;) as an event of its
//! own, which would split a run of text into pieces. Here a run of text comes as one event with its codes still in it, so positions are
//! counted over the whole run, and a part that is only copied is written back exactly as it was.

use quick_xml::events::attributes::Attribute;
use quick_xml::events::{BytesText, Event};

pub struct Reader<'a> {
    inner: quick_xml::Reader<&'a [u8]>,
    /// The event after a run of text, read to find where the run ended.
    next: Option<quick_xml::Result<Event<'a>>>,
}

impl<'a> Reader<'a> {
    pub fn from_str(xml: &'a str) -> Self {
        let mut inner = quick_xml::Reader::from_str(xml);
        // A lone "&" is not allowed in XML. It spoils the text it is in, not the rest of the file.
        inner.config_mut().allow_dangling_amp = true;
        Reader { inner, next: None }
    }

    pub fn read_event(&mut self) -> quick_xml::Result<Event<'a>> {
        let mut run: Option<String> = None;
        loop {
            match self.next.take().unwrap_or_else(|| self.inner.read_event()) {
                Ok(Event::Text(t)) => run.get_or_insert_default().push_str(&t),
                Ok(Event::GeneralRef(r)) => {
                    let run = run.get_or_insert_default();
                    run.push('&');
                    run.push_str(&r);
                    run.push(';');
                }
                other => {
                    let Some(run) = run else { return other };
                    self.next = Some(other);
                    return Ok(Event::Text(BytesText::from_escaped(run)));
                }
            }
        }
    }
}

/// The characters a run of text stands for, with nothing trimmed or changed. Empty when a code in it has no meaning.
pub fn text(t: &BytesText) -> String {
    quick_xml::escape::unescape(t).map(|c| c.into_owned()).unwrap_or_default()
}

/// The characters an attribute's value stands for.
pub fn value(a: &Attribute) -> Option<String> {
    quick_xml::escape::unescape(&a.value).ok().map(|v| v.into_owned())
}
