//! The versioned web schema views are checked against. Only listed
//! elements, attributes and events exist; there is no raw markup, no
//! inline style, no event attribute and no script, style or iframe element.
//! `std/html.fc` repeats the element and attribute rules at run time.

pub const SCHEMA_VERSION: &str = "fastc-html-1";

/// The type an attribute's value must have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrKind {
    /// Any `str`, escaped.
    Text,
    /// A `bool`: present when true.
    Flag,
    /// An `int`.
    Int,
    /// A `LocalUrl` from std.html.
    Url,
    /// One of a fixed set of string literals.
    Enum(&'static [&'static str]),
}

impl AttrKind {
    pub fn name(self) -> &'static str {
        match self {
            AttrKind::Text => "str",
            AttrKind::Flag => "bool",
            AttrKind::Int => "int",
            AttrKind::Url => "LocalUrl",
            AttrKind::Enum(_) => "enum",
        }
    }
}

pub struct Element {
    pub tag: &'static str,
    pub void: bool,
    pub attrs: &'static [(&'static str, AttrKind)],
}

const INPUT_TYPES: &[&str] = &["text", "number", "email", "password", "search", "tel", "url", "checkbox", "radio", "range", "date", "time", "hidden", "submit", "button", "reset"];
const BUTTON_TYPES: &[&str] = &["button", "submit", "reset"];
const METHODS: &[&str] = &["get", "post"];
const SCOPES: &[&str] = &["row", "col", "rowgroup", "colgroup"];
const LOADING: &[&str] = &["lazy", "eager"];
const DIRS: &[&str] = &["ltr", "rtl", "auto"];

/// Global attributes every element accepts, besides `aria.*` and `data.*`.
pub const GLOBAL_ATTRS: &[(&str, AttrKind)] = &[
    ("class", AttrKind::Text),
    ("id", AttrKind::Text),
    ("title", AttrKind::Text),
    ("lang", AttrKind::Text),
    ("dir", AttrKind::Enum(DIRS)),
    ("hidden", AttrKind::Flag),
    ("tabindex", AttrKind::Int),
    ("role", AttrKind::Text),
];

const NONE: &[(&str, AttrKind)] = &[];

pub const ELEMENTS: &[Element] = &[
    Element { tag: "a", void: false, attrs: &[("href", AttrKind::Url), ("rel", AttrKind::Text)] },
    Element { tag: "article", void: false, attrs: NONE },
    Element { tag: "aside", void: false, attrs: NONE },
    Element { tag: "blockquote", void: false, attrs: NONE },
    Element { tag: "br", void: true, attrs: NONE },
    Element { tag: "button", void: false, attrs: &[("type", AttrKind::Enum(BUTTON_TYPES)), ("disabled", AttrKind::Flag), ("name", AttrKind::Text), ("value", AttrKind::Text)] },
    Element { tag: "code", void: false, attrs: NONE },
    Element { tag: "dd", void: false, attrs: NONE },
    Element { tag: "div", void: false, attrs: NONE },
    Element { tag: "dl", void: false, attrs: NONE },
    Element { tag: "dt", void: false, attrs: NONE },
    Element { tag: "em", void: false, attrs: NONE },
    Element { tag: "fieldset", void: false, attrs: &[("disabled", AttrKind::Flag)] },
    Element { tag: "figcaption", void: false, attrs: NONE },
    Element { tag: "figure", void: false, attrs: NONE },
    Element { tag: "footer", void: false, attrs: NONE },
    Element { tag: "form", void: false, attrs: &[("action", AttrKind::Url), ("method", AttrKind::Enum(METHODS))] },
    Element { tag: "h1", void: false, attrs: NONE },
    Element { tag: "h2", void: false, attrs: NONE },
    Element { tag: "h3", void: false, attrs: NONE },
    Element { tag: "h4", void: false, attrs: NONE },
    Element { tag: "h5", void: false, attrs: NONE },
    Element { tag: "h6", void: false, attrs: NONE },
    Element { tag: "header", void: false, attrs: NONE },
    Element { tag: "hr", void: true, attrs: NONE },
    Element { tag: "img", void: true, attrs: &[("src", AttrKind::Url), ("alt", AttrKind::Text), ("width", AttrKind::Int), ("height", AttrKind::Int), ("loading", AttrKind::Enum(LOADING))] },
    Element { tag: "input", void: true, attrs: &[("type", AttrKind::Enum(INPUT_TYPES)), ("name", AttrKind::Text), ("value", AttrKind::Text), ("placeholder", AttrKind::Text), ("required", AttrKind::Flag), ("disabled", AttrKind::Flag), ("readonly", AttrKind::Flag), ("checked", AttrKind::Flag), ("min", AttrKind::Int), ("max", AttrKind::Int), ("step", AttrKind::Int), ("maxlength", AttrKind::Int), ("autocomplete", AttrKind::Text)] },
    Element { tag: "label", void: false, attrs: &[("for", AttrKind::Text)] },
    Element { tag: "legend", void: false, attrs: NONE },
    Element { tag: "li", void: false, attrs: NONE },
    Element { tag: "main", void: false, attrs: NONE },
    Element { tag: "meter", void: false, attrs: &[("value", AttrKind::Int), ("min", AttrKind::Int), ("max", AttrKind::Int)] },
    Element { tag: "nav", void: false, attrs: NONE },
    Element { tag: "ol", void: false, attrs: NONE },
    Element { tag: "option", void: false, attrs: &[("value", AttrKind::Text), ("selected", AttrKind::Flag), ("disabled", AttrKind::Flag)] },
    Element { tag: "output", void: false, attrs: &[("for", AttrKind::Text)] },
    Element { tag: "p", void: false, attrs: NONE },
    Element { tag: "pre", void: false, attrs: NONE },
    Element { tag: "progress", void: false, attrs: &[("value", AttrKind::Int), ("max", AttrKind::Int)] },
    Element { tag: "section", void: false, attrs: NONE },
    Element { tag: "select", void: false, attrs: &[("name", AttrKind::Text), ("value", AttrKind::Text), ("disabled", AttrKind::Flag), ("required", AttrKind::Flag)] },
    Element { tag: "small", void: false, attrs: NONE },
    Element { tag: "span", void: false, attrs: NONE },
    Element { tag: "strong", void: false, attrs: NONE },
    Element { tag: "table", void: false, attrs: NONE },
    Element { tag: "tbody", void: false, attrs: NONE },
    Element { tag: "td", void: false, attrs: NONE },
    Element { tag: "textarea", void: false, attrs: &[("name", AttrKind::Text), ("value", AttrKind::Text), ("placeholder", AttrKind::Text), ("rows", AttrKind::Int), ("disabled", AttrKind::Flag), ("required", AttrKind::Flag)] },
    Element { tag: "th", void: false, attrs: &[("scope", AttrKind::Enum(SCOPES))] },
    Element { tag: "thead", void: false, attrs: NONE },
    Element { tag: "time", void: false, attrs: &[("datetime", AttrKind::Text)] },
    Element { tag: "tr", void: false, attrs: NONE },
    Element { tag: "ul", void: false, attrs: NONE },
];

/// Browser events a handler may listen to.
pub const EVENTS: &[&str] = &["click", "input", "change", "submit", "focus", "blur"];

pub fn element(tag: &str) -> Option<&'static Element> {
    ELEMENTS.binary_search_by(|e| e.tag.cmp(tag)).ok().map(|i| &ELEMENTS[i])
}

/// What a property path means on an element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Property {
    /// An HTML attribute, by its HTML name.
    Attr(String, AttrKind),
    /// `on.click`: an event.
    Event(&'static str),
}

/// Words of `aria.*` and `data.*` names: lowercase ASCII and digits.
fn word(w: &str) -> bool {
    !w.is_empty() && w.len() <= 32 && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && w.as_bytes()[0].is_ascii_lowercase()
}

pub fn property(el: &Element, path: &[&str]) -> Option<Property> {
    match path {
        [name] => el.attrs.iter().chain(GLOBAL_ATTRS).find(|(n, _)| n == name).map(|(n, k)| Property::Attr((*n).into(), *k)),
        ["on", event] => EVENTS.iter().find(|e| *e == event).map(|e| Property::Event(e)),
        ["aria", rest @ ..] | ["data", rest @ ..] if !rest.is_empty() && rest.iter().all(|w| word(w)) && !(path[0] == "data" && rest[0] == "fc") => {
            Some(Property::Attr(format!("{}-{}", path[0], rest.join("-")), AttrKind::Text))
        }
        _ => None,
    }
}

/// Properties that a `bind` may target, and the state type each needs.
pub fn bindable(tag: &str, attr: &str) -> Option<&'static str> {
    match (tag, attr) {
        ("input" | "textarea" | "select", "value") => Some("str"),
        ("input", "checked") => Some("bool"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elements_are_sorted_for_lookup() {
        assert!(ELEMENTS.windows(2).all(|w| w[0].tag < w[1].tag));
        assert!(element("div").is_some() && element("script").is_none() && element("style").is_none() && element("iframe").is_none());
    }

    #[test]
    fn unsafe_properties_do_not_exist() {
        let div = element("div").unwrap();
        for bad in [&["style"][..], &["onclick"], &["on", "load"], &["srcdoc"], &["data", "fc"], &["aria", "Label"]] {
            assert_eq!(property(div, bad), None, "{bad:?}");
        }
        assert_eq!(property(div, &["aria", "label"]), Some(Property::Attr("aria-label".into(), AttrKind::Text)));
        assert_eq!(property(div, &["on", "click"]), Some(Property::Event("click")));
    }
}
