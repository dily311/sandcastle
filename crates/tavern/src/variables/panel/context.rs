#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum HtmlContext {
    #[default]
    Text,
    Tag,
    Attr,
    Address,
    Style,
}
use HtmlContext::*;

// Track address syntax in plain text, CSS and ordinary attribute values.
#[derive(Default)]
struct AddressState {
    prev: [u8; 3],
    parens: usize,
    url: bool,
    after_url: bool,
    quote: Option<u8>,
    escaped: bool,
}
impl AddressState {
    fn feed(&mut self, b: u8) {
        let b = b.to_ascii_lowercase();
        // A quoted or escaped ')' is data, not the end of a CSS URL.
        if self.parens != 0 {
            if self.escaped {
                self.escaped = false;
                return;
            }
            if b == b'\\' {
                self.escaped = true;
                return;
            }
            if let Some(quote) = self.quote {
                if b == quote {
                    self.quote = None;
                }
                return;
            }
            if matches!(b, b'\'' | b'"') {
                self.quote = Some(b);
                return;
            }
        }
        if b == b'(' && (self.parens > 0 || self.after_url || self.prev[2] == b']') {
            self.parens += 1;
        } else if b == b')' {
            self.parens = self.parens.saturating_sub(1);
        }
        if b == b'/' && self.prev[2] == b'/' {
            self.url = true;
        }
        if b.is_ascii_whitespace() || matches!(b, b'\'' | b'"' | b'(' | b')') {
            self.url = false;
        }
        self.prev = [self.prev[1], self.prev[2], b];
        if !b.is_ascii_whitespace() {
            self.after_url = self.prev == *b"url";
        }
    }
}

#[derive(Default)]
pub(super) struct Context {
    mode: HtmlContext,
    address: AddressState,
    word: String,
    space: bool,
    tag_name: bool,
    style: bool,
    quote: Option<u8>,
    started: bool,
    pending_lt: bool,
}

impl Context {
    pub(super) fn current(&self) -> HtmlContext {
        if self.address.url || self.address.parens > 0 {
            Address
        } else if self.pending_lt {
            Tag
        } else {
            self.mode
        }
    }

    fn finish_name(&mut self) {
        if self.tag_name {
            if self.word == "style" {
                self.style = true;
            }
            if self.word == "/style" {
                self.style = false;
            }
            self.tag_name = false;
        }
    }
    fn close_tag(&mut self) {
        self.finish_name();
        self.mode = if self.style { Style } else { Text };
        self.address = Default::default();
    }
    pub(super) fn feed(&mut self, s: &str) {
        for b in s.bytes() {
            match self.mode {
                Text | Style => {
                    if self.pending_lt
                        && (b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?'))
                    {
                        self.pending_lt = false;
                        self.mode = Tag;
                        self.word.clear();
                        self.word.push(b.to_ascii_lowercase() as char);
                        self.tag_name = true;
                        self.space = false;
                        self.address = Default::default();
                    } else {
                        self.pending_lt = b == b'<';
                        self.address.feed(b);
                    }
                }
                Tag => match b {
                    b'>' => self.close_tag(),
                    b'=' => {
                        self.mode = if matches!(
                            self.word.as_str(),
                            "src"
                                | "srcset"
                                | "poster"
                                | "href"
                                | "xlink:href"
                                | "background"
                                | "action"
                                | "formaction"
                                | "data"
                                | "cite"
                                | "ping"
                                | "srcdoc"
                        ) {
                            Address
                        } else {
                            Attr
                        };
                        self.started = false;
                        self.quote = None;
                        self.tag_name = false;
                        self.word.clear();
                    }
                    _ if b.is_ascii_whitespace() || b == b'/' => {
                        self.finish_name();
                        self.space = true;
                    }
                    _ => {
                        if self.space {
                            self.word.clear();
                            self.space = false;
                        }
                        self.word.push(b.to_ascii_lowercase() as char);
                    }
                },
                Attr | Address => {
                    if self.quote == Some(b)
                        || (self.quote.is_none() && self.started && b.is_ascii_whitespace())
                    {
                        self.mode = Tag;
                        self.address = Default::default();
                    } else if self.quote.is_none() && b == b'>' {
                        self.close_tag();
                    } else if !self.started && matches!(b, b'\'' | b'"') {
                        self.quote = Some(b);
                        self.started = true;
                    } else if self.started || !b.is_ascii_whitespace() {
                        self.started = true;
                        self.address.feed(b);
                    }
                }
            }
        }
    }
}
