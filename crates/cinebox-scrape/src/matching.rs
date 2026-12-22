//! 候选打分与自动匹配。与刮削源无关，所有刮削器共用。

use crate::model::{Candidate, Query};

fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .trim_start_matches("the")
        .to_string()
}

/// 两个片名的相似度 0–1：完全一致 1，包含 0.6（"Metropolis" 与 "Berlin: Symphony of a Metropolis" 不该接近），否则按字符二元组的重合比例
fn similarity(a: &str, b: &str) -> f64 {
    let (a, b) = (normalize(a), normalize(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    if a.contains(&b) || b.contains(&a) {
        return 0.6;
    }
    let grams = |s: &str| -> Vec<(char, char)> {
        let c: Vec<char> = s.chars().collect();
        c.windows(2).map(|w| (w[0], w[1])).collect()
    };
    let (ga, gb) = (grams(&a), grams(&b));
    if ga.is_empty() || gb.is_empty() {
        return 0.0;
    }
    let common = ga.iter().filter(|g| gb.contains(g)).count();
    (2.0 * common as f64) / (ga.len() + gb.len()) as f64
}

/// 给候选打分并按分数从高到低排序
pub fn rank(q: &Query, mut cands: Vec<Candidate>) -> Vec<Candidate> {
    for c in &mut cands {
        // 文件名里的番号命中候选（标题 / 副标题 / 链接）时直接判为满分
        let wanted: Vec<String> = q.titles.iter().flat_map(|t| crate::jav::guess_candidates(t)).collect();
        let code_hit = !wanted.is_empty() && wanted.iter().any(|w| {
            let w = w.to_uppercase();
            c.title.to_uppercase().contains(&w)
                || c.subtitle.as_deref().is_some_and(|s| s.to_uppercase().contains(&w))
                || c.id.to_uppercase().contains(&w)
        });
        if code_hit {
            c.score = 1.0;
            continue;
        }
        let title = q.titles.iter().map(|t| similarity(t, &c.title)).fold(0.0, f64::max);
        let year = match (q.year, c.year) {
            (Some(a), Some(b)) if a == b => 0.25,
            (Some(a), Some(b)) if (a - b).abs() == 1 => 0.1,
            (Some(_), Some(_)) => -0.35,
            _ => 0.0,
        };
        // 电影优先；剧集、视频游戏等降权
        let kind = match c.kind.as_deref() {
            Some("movie") | Some("tvMovie") => 0.05,
            Some("video") | Some("short") => -0.05,
            Some(_) => -0.25,
            None => 0.0,
        };
        c.score = (title * 0.75 + year + kind).clamp(0.0, 1.0);
    }
    cands.sort_by(|a, b| b.score.total_cmp(&a.score));
    cands
}

/// 自动匹配：最高分足够高、且明显高于第二名时才采用，避免选错
pub fn auto_pick(ranked: &[Candidate]) -> Option<&Candidate> {
    let first = ranked.first()?;
    let second = ranked.get(1).map(|c| c.score).unwrap_or(0.0);
    (first.score >= 0.75 && first.score - second >= 0.1).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: &str, title: &str, year: i64, kind: &str) -> Candidate {
        Candidate { id: id.into(), title: title.into(), year: Some(year), kind: Some(kind.into()), poster: None, subtitle: None, score: 0.0 }
    }

    #[test]
    fn picks_exact_title_and_year() {
        let q = Query { titles: vec!["Metropolis".into()], year: Some(1927), external_ids: vec![] };
        let r = rank(&q, vec![c("2", "Metropolis", 2001, "movie"), c("1", "Metropolis", 1927, "movie"), c("3", "Berlin: Symphony of a Metropolis", 1927, "movie")]);
        assert_eq!(r[0].id, "1");
        assert_eq!(auto_pick(&r).map(|x| x.id.as_str()), Some("1"));
    }

    #[test]
    fn refuses_ambiguous() {
        let q = Query { titles: vec!["Metropolis".into()], year: None, external_ids: vec![] };
        let r = rank(&q, vec![c("1", "Metropolis", 1927, "movie"), c("2", "Metropolis", 2001, "movie")]);
        assert!(auto_pick(&r).is_none(), "两部同名且没有年份时不自动选");
    }

    #[test]
    fn junk_query_has_no_match() {
        let q = Query { titles: vec!["1510073437".into()], year: None, external_ids: vec![] };
        let r = rank(&q, vec![c("1", "Some Movie", 2010, "movie")]);
        assert!(auto_pick(&r).is_none());
    }
}

