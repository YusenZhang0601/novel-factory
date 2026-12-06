use crate::error::{AppError, AppResult};
use crate::storage::book_fs::{load_book_config_sync, read_chapter_content_sync};
use crate::storage::importer::strip_legacy_graph_links;
use crate::storage::sqlite::{db_path_for, list_chapters_sync, open_db_sync};
use std::io::{Cursor, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::CompressionMethod;

pub struct ExportBundle {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    pub filename: String,
}

/// Exports 100% pure manuscript content in `md`, `txt`, or `epub` format (zero internal metadata/pollution).
pub fn export_book_sync(
    bdir: &Path,
    format: &str,
    from_chapter: u32,
    to_chapter: u32,
) -> AppResult<ExportBundle> {
    let cfg = load_book_config_sync(bdir)?;
    let conn = open_db_sync(&db_path_for(bdir))?;
    let chapters: Vec<_> = list_chapters_sync(&conn)?
        .into_iter()
        .filter(|c| c.chapter_index >= from_chapter && c.chapter_index <= to_chapter)
        .collect();

    let mut pure_chapters: Vec<(u32, String, String)> = Vec::new();
    for ch in chapters {
        let raw = read_chapter_content_sync(bdir, ch.chapter_index)?;
        let (clean, _) = strip_legacy_graph_links(&raw);
        pure_chapters.push((ch.chapter_index, ch.title, clean));
    }

    match format.to_ascii_lowercase().as_str() {
        "md" | "markdown" => {
            let mut buf = format!("# {}\n\n", cfg.title);
            for (num, title, content) in pure_chapters {
                if !content.trim_start().starts_with('#') {
                    buf.push_str(&format!("## 第{}章 {}\n\n", num, title));
                }
                buf.push_str(content.trim());
                buf.push_str("\n\n");
            }
            Ok(ExportBundle {
                bytes: buf.into_bytes(),
                content_type: "text/markdown; charset=utf-8",
                filename: format!("{}.md", cfg.id),
            })
        }
        "txt" | "text" => {
            let mut buf = format!("{}\n\n", cfg.title);
            for (num, title, content) in pure_chapters {
                buf.push_str(&format!("第{}章 {}\n", num, title));
                for line in content.lines() {
                    let t = line.trim();
                    if t.starts_with('#') {
                        continue;
                    }
                    buf.push_str(line);
                    buf.push('\n');
                }
                buf.push('\n');
            }
            Ok(ExportBundle {
                bytes: buf.into_bytes(),
                content_type: "text/plain; charset=utf-8",
                filename: format!("{}.txt", cfg.id),
            })
        }
        "epub" => {
            let bytes = build_epub(&cfg.id, &cfg.title, &cfg.author, &pure_chapters)?;
            Ok(ExportBundle {
                bytes,
                content_type: "application/epub+zip",
                filename: format!("{}.epub", cfg.id),
            })
        }
        other => Err(AppError::BadRequest(format!(
            "Unsupported export format '{other}'; expected md, txt, or epub"
        ))),
    }
}

fn build_epub(
    book_id: &str,
    title: &str,
    author: &str,
    chapters: &[(u32, String, String)],
) -> AppResult<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut cursor);

    // EPUB requires uncompressed mimetype as first entry
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    zip.start_file("mimetype", stored)
        .map_err(|e| AppError::Internal(format!("EPUB zip error: {e}")))?;
    zip.write_all(b"application/epub+zip")?;

    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    zip.start_file("META-INF/container.xml", deflated)
        .map_err(|e| AppError::Internal(format!("EPUB zip error: {e}")))?;
    zip.write_all(
        br#"<?xml version="1.0" encoding="UTF-8"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles>
    <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
  </rootfiles>
</container>"#,
    )?;

    let mut manifest_items = String::new();
    let mut spine_items = String::new();
    let mut nav_items = String::new();

    for (num, ch_title, body) in chapters {
        let fname = format!("ch{:03}.xhtml", num);
        let id = format!("ch{:03}", num);
        let esc_title = xml_escape(ch_title);
        manifest_items.push_str(&format!(
            "    <item id=\"{id}\" href=\"{fname}\" media-type=\"application/xhtml+xml\"/>\n"
        ));
        spine_items.push_str(&format!("    <itemref idref=\"{id}\"/>\n"));
        nav_items.push_str(&format!(
            "      <li><a href=\"{fname}\">{}</a></li>\n",
            esc_title
        ));

        let mut paragraphs = String::new();
        for line in body.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            paragraphs.push_str(&format!("<p>{}</p>\n", xml_escape(trimmed)));
        }

        let xhtml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>{esc_title}</title></head>
<body>
<h1>{esc_title}</h1>
{paragraphs}
</body>
</html>"#
        );
        zip.start_file(format!("OEBPS/{fname}"), deflated)
            .map_err(|e| AppError::Internal(format!("EPUB zip error: {e}")))?;
        zip.write_all(xhtml.as_bytes())?;
    }

    let nav = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><title>Table of Contents</title></head>
<body>
  <nav epub:type="toc">
    <h1>{}</h1>
    <ol>
{nav_items}
    </ol>
  </nav>
</body>
</html>"#,
        xml_escape(title)
    );
    zip.start_file("OEBPS/nav.xhtml", deflated)
        .map_err(|e| AppError::Internal(format!("EPUB zip error: {e}")))?;
    zip.write_all(nav.as_bytes())?;

    let author_name = if author.is_empty() { "Author" } else { author };
    let opf = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="BookId">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="BookId">urn:novel-factory:{}</dc:identifier>
    <dc:title>{}</dc:title>
    <dc:creator>{}</dc:creator>
    <dc:language>zh</dc:language>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
{manifest_items}  </manifest>
  <spine>
{spine_items}  </spine>
</package>"#,
        xml_escape(book_id),
        xml_escape(title),
        xml_escape(author_name)
    );
    zip.start_file("OEBPS/content.opf", deflated)
        .map_err(|e| AppError::Internal(format!("EPUB zip error: {e}")))?;
    zip.write_all(opf.as_bytes())?;

    zip.finish()
        .map_err(|e| AppError::Internal(format!("EPUB finalize error: {e}")))?;
    Ok(cursor.into_inner())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
