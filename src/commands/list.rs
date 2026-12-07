use super::{client, print_json};
use crate::api::ListQuery;
use crate::cli::{ListArgs, ListOpts, SearchArgs};
use crate::error::{Error, Result};
use crate::models::{Page, Pagination, Snippet};
use crate::ui::{self, Ctx, pad, truncate};
use colored::Colorize;

/// Page size used when fetching everything.
const ALL_PAGE_SIZE: u32 = 100;

pub fn list(ctx: &Ctx, args: &ListArgs) -> Result<()> {
    run(ctx, args.search.clone(), &args.opts)
}

pub fn search(ctx: &Ctx, args: &SearchArgs) -> Result<()> {
    run(ctx, Some(args.query.clone()), &args.opts)
}

fn run(ctx: &Ctx, search: Option<String>, opts: &ListOpts) -> Result<()> {
    let offset = (opts.page - 1)
        .checked_mul(u64::from(opts.limit))
        .ok_or_else(|| Error::invalid("page number is too large"))?;
    let client = client(ctx)?;
    let mut query = ListQuery {
        limit: opts.limit,
        offset,
        search,
        search_code: opts.search_code,
        language: opts.language.clone(),
        categories: super::form::clean_categories(&opts.category),
        favorites: opts.favorites,
        pinned: opts.pinned,
        recycled: opts.recycled,
        sort: opts.sort,
    };

    let page = if opts.all {
        query.limit = ALL_PAGE_SIZE;
        query.offset = 0;
        let mut data: Vec<Snippet> = Vec::new();
        loop {
            let page = client.list_snippets(&query)?;
            let fetched = page.data.len() as u64;
            let total = page.pagination.total;
            let more = page.pagination.has_more && fetched > 0;
            data.extend(page.data);
            if !more {
                break Page {
                    pagination: Pagination {
                        total,
                        offset: 0,
                        limit: data.len() as u64,
                        has_more: false,
                    },
                    data,
                };
            }
            query.offset += fetched;
        }
    } else {
        client.list_snippets(&query)?
    };

    if ctx.json {
        return print_json(&page);
    }

    if page.data.is_empty() {
        ctx.info("No snippets found");
        return Ok(());
    }
    ui::out(render_table(&page.data));
    ctx.info(footer(&page.pagination, page.data.len(), opts.all));
    Ok(())
}

fn footer(p: &Pagination, shown: usize, all: bool) -> String {
    if all || p.limit == 0 {
        return format!("{shown} of {} snippets", p.total);
    }
    let first = p.offset + 1;
    let last = p.offset + shown as u64;
    let pages = p.total.div_ceil(p.limit).max(1);
    let page = p.offset / p.limit + 1;
    format!(
        "Snippets {first}-{last} of {} (page {page}/{pages})",
        p.total
    )
}

fn flags(s: &Snippet) -> String {
    let mut f = Vec::new();
    if s.is_favorite {
        f.push("★");
    }
    if s.is_pinned {
        f.push("📌");
    }
    f.join(" ")
}

/// Render the snippet table (header and one line per snippet).
fn render_table(snippets: &[Snippet]) -> String {
    const TITLE_MAX: usize = 40;
    const CATEGORY_MAX: usize = 30;
    const DESC_MAX: usize = 50;

    let rows: Vec<[String; 6]> = snippets
        .iter()
        .map(|s| {
            [
                s.id.to_string(),
                truncate(&s.title, TITLE_MAX),
                truncate(&s.categories.join(","), CATEGORY_MAX),
                s.fragments.len().to_string(),
                flags(s),
                truncate(&s.description, DESC_MAX),
            ]
        })
        .collect();
    let headers = ["ID", "TITLE", "CATEGORIES", "FILES", "FLAGS", "DESCRIPTION"];

    // Flags and description are the last columns, so they need no common width.
    let widths: Vec<usize> = (0..4)
        .map(|i| {
            rows.iter()
                .map(|r| r[i].chars().count())
                .chain([headers[i].len()])
                .max()
                .unwrap_or(0)
        })
        .collect();

    let mut out = String::new();
    let head: Vec<String> = (0..4).map(|i| pad(headers[i], widths[i])).collect();
    out.push_str(&format!(
        "{}\n",
        format!("{}  {}  {}", head.join("  "), "FLAGS ", "DESCRIPTION")
            .bold()
            .underline()
    ));
    for r in &rows {
        let id = pad(&r[0], widths[0]).bright_purple();
        let title = pad(&r[1], widths[1]).bold();
        let cats = pad(&r[2], widths[2]);
        let files = pad(&r[3], widths[3]);
        let flag = pad(&r[4], 5);
        let desc = r[5].dimmed();
        out.push_str(&format!("{id}  {title}  {cats}  {files}  {flag}  {desc}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Fragment;

    #[test]
    fn table_has_columns_and_truncates_by_chars() {
        colored::control::set_override(false);
        let s = Snippet {
            id: 7,
            title: "Ünïcödé title".into(),
            description: "日本語".repeat(30),
            categories: vec!["a".into(), "b".into()],
            fragments: vec![Fragment::default(), Fragment::default()],
            is_favorite: true,
            is_pinned: true,
            ..Default::default()
        };
        let t = render_table(&[s]);
        let lines: Vec<&str> = t.lines().collect();
        assert!(lines[0].starts_with("ID"));
        assert!(lines[1].contains("Ünïcödé title"));
        assert!(lines[1].contains("a,b"));
        assert!(lines[1].contains("★ 📌"));
        assert!(lines[1].ends_with('…'));
    }

    #[test]
    fn footer_text() {
        let p = Pagination {
            total: 57,
            offset: 20,
            limit: 20,
            has_more: true,
        };
        assert_eq!(footer(&p, 20, false), "Snippets 21-40 of 57 (page 2/3)");
        assert_eq!(footer(&p, 57, true), "57 of 57 snippets");
    }
}
