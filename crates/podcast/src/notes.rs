//! What a feed says about a Podcast or an Episode: the HTML of strangers, taken down to plain
//! text. The window never gets HTML.

/// Notes longer than this are cut: a feed can say anything.
const MOST: usize = 100_000;

fn entity(name: &str) -> Option<String> {
    let known = match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" | "ldquo" | "rdquo" => "\"",
        "apos" | "rsquo" | "lsquo" => "'",
        "nbsp" => " ",
        "ndash" => "–",
        "mdash" => "—",
        "hellip" => "…",
        "bull" => "•",
        "copy" => "©",
        "eacute" => "é",
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            return char::from_u32(code).filter(|c| !c.is_control()).map(String::from);
        }
    };
    Some(known.into())
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let found = rest.find(';').filter(|end| *end <= 10).and_then(|end| Some((entity(&rest[1..end])?, end)));
        match found {
            Some((text, end)) => {
                out.push_str(&text);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Runs of white space become one space, as HTML has it.
fn push_words(out: &mut String, text: &str) {
    for c in text.chars() {
        if !c.is_whitespace() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with(char::is_whitespace) {
            out.push(' ');
        }
    }
}

fn end_line(out: &mut String) {
    while out.ends_with(' ') {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

/// The text of `html`, one line for each paragraph, list item or line break.
pub fn plain(html: &str) -> String {
    let html = &html[..html.floor_char_boundary(MOST)];
    let marked = ["</", "<br", "<p", "<li"].iter().any(|tag| html.contains(tag));
    let mut out = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        text(&mut out, &rest[..at], marked);
        rest = &rest[at..];
        // "a < b" is not a tag.
        if !rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!') {
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        let Some(close) = rest.find('>') else {
            rest = "";
            break;
        };
        let name: String = rest[1..close].chars().take_while(|c| *c == '/' || c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        rest = &rest[close + 1..];
        match name.trim_end_matches('/') {
            "script" | "style" => {
                // Lowercasing ASCII only keeps every byte where it was.
                let end = rest.to_ascii_lowercase().find(&format!("</{name}"));
                rest = end.map_or("", |at| &rest[at..]);
            }
            "li" => {
                end_line(&mut out);
                out.push_str("• ");
            }
            "br" | "p" | "/p" | "div" | "/div" | "/li" | "ul" | "/ul" | "ol" | "/ol" | "tr" | "hr" | "blockquote" | "/blockquote" | "h1" | "/h1" | "h2" | "/h2" | "h3" | "/h3"
            | "h4" | "/h4" => end_line(&mut out),
            _ => {}
        }
    }
    text(&mut out, rest, marked);
    out.trim().to_string()
}

/// In notes without tags, line breaks are what the writer had.
fn text(out: &mut String, text: &str, marked: bool) {
    let text = unescape(text);
    if marked {
        return push_words(out, &text);
    }
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            end_line(out);
        }
        push_words(out, line);
    }
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn html_becomes_lines_of_text() {
        let html = "<p onclick=\"x()\">Hi &amp; <b>welcome</b>&nbsp;all</p><script>alert('<p>no</p>')</script>\
            <ul><li>One</li><li>Two</li></ul><a href='javascript:x()'>Site</a><img src=x onerror=y>";
        assert_eq!(plain(html), "Hi & welcome all\n• One\n• Two\nSite");
        // What was escaped once is text, not a tag.
        assert_eq!(plain("&lt;script&gt;x"), "<script>x");
        assert_eq!(plain("1 < 2\nnext & last"), "1 < 2\nnext & last");
        assert_eq!(plain("open <b"), "open");
        assert_eq!(plain("日本語の<br/>メモ"), "日本語の\nメモ");
    }
}
