//! Just enough of SVG to read the wallpaper sources in wallpapers/svg (written by build.py): the
//! tags with their attributes, and the `M`/`L` paths of the streamlines, contours and crests.
//! Their geometry is what the lines of the live wallpapers are drawn from.

pub struct Tag<'a> {
    pub name: &'a str,
    attrs: Vec<(&'a str, &'a str)>,
}

impl<'a> Tag<'a> {
    pub fn get(&self, key: &str) -> Option<&'a str> {
        self.attrs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }

    pub fn num(&self, key: &str) -> Option<f32> {
        self.get(key)?.parse().ok()
    }
}

/// Every opening or self-closing tag, in document order.
pub fn tags(svg: &str) -> Vec<Tag<'_>> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(open) = svg[at..].find('<') {
        let start = at + open + 1;
        let Some(len) = svg[start..].find('>') else {
            break;
        };
        let body = &svg[start..start + len];
        at = start + len + 1;
        if body.starts_with(['/', '?', '!']) {
            continue;
        }
        out.push(parse_tag(body));
    }
    out
}

fn parse_tag(body: &str) -> Tag<'_> {
    let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
    let mut rest = &body[name_end..];
    let mut attrs = Vec::new();
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim();
        let after = &rest[eq + 1..];
        if !after.starts_with('"') {
            break;
        }
        let Some(close) = after[1..].find('"') else {
            break;
        };
        attrs.push((key, &after[1..1 + close]));
        rest = &after[2 + close..];
    }
    Tag {
        name: &body[..name_end],
        attrs,
    }
}

fn commands(d: &str) -> Vec<(char, Vec<f32>)> {
    fn flush(number: &mut String, out: &mut [(char, Vec<f32>)]) {
        if !number.is_empty() {
            if let (Some(last), Ok(value)) = (out.last_mut(), number.parse::<f32>()) {
                last.1.push(value);
            }
            number.clear();
        }
    }

    let mut out: Vec<(char, Vec<f32>)> = Vec::new();
    let mut number = String::new();
    for c in d.chars() {
        if c.is_ascii_alphabetic() && c != 'e' && c != 'E' {
            flush(&mut number, &mut out);
            out.push((c, Vec::new()));
        } else if c == ' ' || c == ',' {
            flush(&mut number, &mut out);
        } else if c == '-' && !number.is_empty() && !number.ends_with(['e', 'E']) {
            flush(&mut number, &mut out);
            number.push(c);
        } else {
            number.push(c);
        }
    }
    flush(&mut number, &mut out);
    out
}

/// The subpaths of a path made of `M`, `L` and `Z`; anything else ends the reading.
pub fn subpaths(d: &str) -> Vec<Vec<[f32; 2]>> {
    let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
    for (command, numbers) in commands(d) {
        match command {
            'M' | 'L' => {
                for (index, pair) in numbers.as_chunks::<2>().0.iter().enumerate() {
                    let point = [pair[0], pair[1]];
                    if command == 'M' && index == 0 {
                        out.push(vec![point]);
                    } else if let Some(last) = out.last_mut() {
                        last.push(point);
                    }
                }
            }
            'Z' | 'z' => {
                if let Some(last) = out.last_mut()
                    && let Some(first) = last.first().copied()
                {
                    last.push(first);
                }
            }
            _ => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tags_and_attributes() {
        let svg = r##"<?xml?><svg width="10"><circle cx="1.5" cy="-2" r="3" fill="#62b7c9"/><text x="1">a &gt; b</text></svg>"##;
        let found = tags(svg);
        let circle = found.iter().find(|t| t.name == "circle").unwrap();
        assert_eq!(circle.num("cx"), Some(1.5));
        assert_eq!(circle.num("cy"), Some(-2.0));
        assert_eq!(circle.get("fill"), Some("#62b7c9"));
        assert!(found.iter().any(|t| t.name == "text"));
    }

    #[test]
    fn reads_lines_without_separators_before_minus_signs() {
        let paths = subpaths("M-59.9 725.0L-54.9 725.4L-50.0 725.8");
        assert_eq!(
            paths,
            vec![vec![[-59.9, 725.0], [-54.9, 725.4], [-50.0, 725.8]]]
        );
        let pieces = subpaths("M1192.0 605.2L1188.6 608.0M1200.0 601.7L1192.0 605.2");
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1], vec![[1200.0, 601.7], [1192.0, 605.2]]);
    }

    #[test]
    fn closing_returns_to_the_start() {
        let paths = subpaths("M0 0L4 0L4 4Z");
        assert_eq!(paths[0].last(), Some(&[0.0, 0.0]));
    }
}
