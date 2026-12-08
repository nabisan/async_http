use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    pub(crate) head: String,
    pub(crate) reason: Range<usize>,
    pub(crate) fields: Vec<(Range<usize>, Range<usize>)>,
}

impl Response {
    pub fn new() -> Response {
        Response::default()
    }

    pub fn reason(&self) -> &str {
        &self.head[self.reason.clone()]
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v)
    }

    pub fn headers(&self) -> impl Iterator<Item = (&str, &str)> {
        self.fields
            .iter()
            .map(|(n, v)| (&self.head[n.clone()], &self.head[v.clone()]))
    }

    pub(crate) fn clear(&mut self) {
        self.status = 0;
        self.body.clear();
        self.head.clear();
        self.reason = 0..0;
        self.fields.clear();
    }
}
