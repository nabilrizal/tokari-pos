use tokari_print::{Line, Paper, pdf};

fn line(text: &str, bold: bool) -> Line {
    Line {
        text: text.into(),
        bold,
    }
}

fn sample() -> Vec<Line> {
    vec![
        line("           Toko Maju", true),
        line("--------------------------------", false),
        line("  5 pcs x 3.500           17.500", false),
        line("TOTAL                     25.500", true),
    ]
}

/// Width and height of the first page, in points.
fn page_size(bytes: &[u8]) -> (f32, f32) {
    let doc = lopdf::Document::load_mem(bytes).unwrap();
    let id = *doc.get_pages().values().next().unwrap();
    let media = doc
        .get_dictionary(id)
        .unwrap()
        .get(b"MediaBox")
        .unwrap()
        .as_array()
        .unwrap();
    let n = |i: usize| media[i].as_float().unwrap();
    (n(2) - n(0), n(3) - n(1))
}

#[test]
fn starts_with_pdf_header() {
    assert!(pdf(&sample(), Paper::Mm58).unwrap().starts_with(b"%PDF"));
}

#[test]
fn page_width_matches_paper() {
    for (paper, width) in [(Paper::Mm58, 164.4), (Paper::Mm80, 226.8)] {
        let got = page_size(&pdf(&sample(), paper).unwrap()).0;
        assert!((got - width).abs() < 0.5, "{got}");
    }
}

#[test]
fn contains_every_line_text() {
    let bytes = pdf(&sample(), Paper::Mm58).unwrap();
    let squash = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let text = squash(&pdf_extract::extract_text_from_mem(&bytes).unwrap());
    for l in sample() {
        assert!(
            text.contains(&squash(&l.text)),
            "{:?} not in {text:?}",
            l.text
        );
    }
}

#[test]
fn height_grows_with_lines() {
    let short = page_size(&pdf(&sample()[..1], Paper::Mm58).unwrap()).1;
    let long = page_size(&pdf(&sample(), Paper::Mm58).unwrap()).1;
    assert!(long > short);
}

#[test]
fn empty_receipt_is_still_a_page() {
    assert!(page_size(&pdf(&[], Paper::Mm58).unwrap()).1 > 0.0);
}
