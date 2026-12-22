//! 拼音与全文索引用的文本处理。

use pinyin::ToPinyin;

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F)
}

pub(crate) fn has_cjk(s: &str) -> bool {
    s.chars().any(is_cjk)
}

/// 标题全拼，用于排序与分组：「星际穿越」→ "xingjichuanyue"；非中文字符转小写保留。
pub fn pinyin_full(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for (c, py) in s.chars().zip(s.to_pinyin()) {
        match py {
            Some(p) => out.push_str(p.plain()),
            None if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            None if c.is_whitespace() => out.push(' '),
            None => {}
        }
    }
    out.trim().to_string()
}

/// 写入搜索索引 pinyin 列的内容：逐字拼音 + 连写全拼 + 首字母。
/// 「星际穿越」→ "xing ji chuan yue xingjichuanyue xjcy"，于是 `xjc*`、`xingji*`、`chuan` 都能命中。
pub fn pinyin_search_terms(s: &str) -> String {
    if !has_cjk(s) {
        return String::new();
    }
    let mut syllables = Vec::new();
    let mut initials = String::new();
    for (c, py) in s.chars().zip(s.to_pinyin()) {
        match py {
            Some(p) => {
                syllables.push(p.plain().to_string());
                initials.push_str(p.first_letter());
            }
            None if c.is_ascii_alphanumeric() => {
                syllables.push(c.to_ascii_lowercase().to_string());
                initials.push(c.to_ascii_lowercase());
            }
            None => {}
        }
    }
    let joined: String = syllables.concat();
    format!("{} {} {}", syllables.join(" "), joined, initials)
}

/// 写入 title / people 列前，把汉字逐个用空格隔开，使 unicode61 分词器能按单字建索引，
/// 任意连续子串都可以用短语查询命中，不依赖中文分词词典。
pub(crate) fn spaced_cjk(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for c in s.chars() {
        if is_cjk(c) {
            out.push(' ');
            out.push(c);
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// 把用户输入转成 FTS5 查询：每个词一个条件，全部满足（AND）。
/// 中文词 → 单字短语 `"星 际"`；其他词 → 前缀 `"xjc"*`。用户输入里的引号等符号被清理，避免语法错误。
pub(crate) fn fts_query(input: &str) -> Option<String> {
    let mut parts = Vec::new();
    for raw in input.split_whitespace() {
        let mut cjk = String::new();
        let mut latin = String::new();
        let flush_latin = |latin: &mut String, parts: &mut Vec<String>| {
            if !latin.is_empty() {
                parts.push(format!("\"{}\"*", latin.to_lowercase()));
                latin.clear();
            }
        };
        for c in raw.chars() {
            if is_cjk(c) {
                flush_latin(&mut latin, &mut parts);
                if !cjk.is_empty() {
                    cjk.push(' ');
                }
                cjk.push(c);
            } else if c.is_alphanumeric() {
                if !cjk.is_empty() {
                    parts.push(format!("\"{cjk}\""));
                    cjk.clear();
                }
                latin.push(c);
            } else {
                flush_latin(&mut latin, &mut parts);
                if !cjk.is_empty() {
                    parts.push(format!("\"{cjk}\""));
                    cjk.clear();
                }
            }
        }
        flush_latin(&mut latin, &mut parts);
        if !cjk.is_empty() {
            parts.push(format!("\"{cjk}\""));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" AND "))
    }
}

/// 模糊搜索用的 LIKE 模式：去掉空格和符号后，按顺序出现即可，中间允许夹其他字符。
/// "黑国" 匹配 "黑客帝国"，"mtrx" 匹配 "The Matrix"，"atrix" 匹配 "Matrix"。少于 2 个字时不做模糊匹配。
pub(crate) fn fuzzy_like(input: &str) -> Option<String> {
    let chars: Vec<char> = input.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    if chars.len() < 2 {
        return None;
    }
    let mut p = String::from("%");
    for c in chars {
        p.push(c);
        p.push('%');
    }
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinyin() {
        assert_eq!(pinyin_full("星际穿越"), "xingjichuanyue");
        assert_eq!(pinyin_full("The Matrix"), "the matrix");
        assert_eq!(pinyin_search_terms("星际穿越"), "xing ji chuan yue xingjichuanyue xjcy");
        assert_eq!(pinyin_search_terms("Metropolis"), "");
    }

    #[test]
    fn query() {
        assert_eq!(fts_query("星际").unwrap(), "\"星 际\"");
        assert_eq!(fts_query("xjc").unwrap(), "\"xjc\"*");
        assert_eq!(fts_query("大都会 lang").unwrap(), "\"大 都 会\" AND \"lang\"*");
        assert_eq!(fts_query("Dr.\"Caligari").unwrap(), "\"dr\"* AND \"caligari\"*");
        assert!(fts_query("  \"* ").is_none());
    }

    #[test]
    fn fuzzy() {
        assert_eq!(fuzzy_like("黑 国").unwrap(), "%黑%国%");
        assert_eq!(fuzzy_like("MtRx").unwrap(), "%m%t%r%x%");
        assert!(fuzzy_like("a").is_none());
    }
}
