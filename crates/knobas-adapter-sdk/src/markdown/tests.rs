use super::from_html;

#[test]
fn headings_and_paragraphs_are_atx_headings_and_blank_line_separated_paragraphs() {
    assert_eq!(
        from_html("<h1>Tides</h1><p>Spring  tides\n run high.</p><h3>Neap</h3><p>Low.</p>"),
        "# Tides\n\nSpring tides run high.\n\n### Neap\n\nLow."
    );
}

#[test]
fn loose_text_and_text_in_wrappers_is_a_paragraph_of_its_own() {
    assert_eq!(
        from_html("Before<div>Inside <span>a span</span></div>after"),
        "Before\n\nInside a span\n\nafter"
    );
}

#[test]
fn emphasis_is_starred_and_struck_text_is_tilded() {
    assert_eq!(
        from_html("<p><strong>bold</strong>, <b>b</b>, <em>em</em>, <i>i</i>, <del>gone</del></p>"),
        "**bold**, **b**, *em*, *i*, ~~gone~~"
    );
}

/// `<em> a </em>` as `* a *` is no emphasis in Markdown: the spaces move out.
#[test]
fn the_spaces_at_an_emphasis_s_edges_move_outside_its_marks() {
    assert_eq!(
        from_html("<p>a<em> calm </em>sea<strong> </strong>today</p>"),
        "a *calm* sea today"
    );
}

#[test]
fn a_link_is_bracketed_and_a_link_with_no_text_is_its_address() {
    assert_eq!(
        from_html(
            "<p>See <a href=\"https://example.com/a?b=1&amp;c=2\">the <em>chart</em></a> \
             or <a href=\"https://example.com/x\"></a>.</p>"
        ),
        "See [the *chart*](https://example.com/a?b=1&c=2) or <https://example.com/x>."
    );
}

#[test]
fn a_link_address_with_spaces_or_brackets_is_encoded_and_a_script_link_is_its_text() {
    assert_eq!(
        from_html(
            "<p><a href=\"/a b(1)\">x</a> <a href=\"javascript:alert(1)\">y</a> <a>z</a></p>"
        ),
        "[x](/a%20b%281%29) y z"
    );
}

#[test]
fn an_image_is_its_alt_text_and_address() {
    assert_eq!(
        from_html("<p><img src=\"/chart.png\" alt=\"Tide chart\"> <img alt=\"none\"></p>"),
        "![Tide chart](/chart.png)"
    );
}

#[test]
fn lists_nest_and_number_from_their_start() {
    assert_eq!(
        from_html(
            "<ul><li>one<ul><li>one a</li><li>one b</li></ul></li><li>two</li></ul>\
             <ol start=\"3\"><li>three</li><li>four<ol><li>four a</li></ol></li></ol>"
        ),
        "- one\n  - one a\n  - one b\n- two\n\n3. three\n4. four\n   1. four a"
    );
}

#[test]
fn a_list_item_s_paragraphs_are_indented_under_its_marker() {
    assert_eq!(
        from_html("<ol><li><p>first</p><p>more</p></li><li>second</li></ol>"),
        "1. first\n\n   more\n2. second"
    );
}

#[test]
fn a_checkbox_in_an_item_is_a_task_mark() {
    assert_eq!(
        from_html(
            "<ul><li><input type=\"checkbox\" checked> done</li>\
             <li><input type=\"checkbox\"> open</li></ul>"
        ),
        "- [x] done\n- [ ] open"
    );
}

#[test]
fn inline_code_is_fenced_longer_than_the_backticks_it_holds() {
    assert_eq!(
        from_html("<p>Run <code>tide --now</code> or <code>a`b</code> or <kbd>`x</kbd></p>"),
        "Run `tide --now` or ``a`b`` or `` `x ``"
    );
}

#[test]
fn a_pre_block_is_a_fence_that_keeps_its_language_and_its_whitespace() {
    assert_eq!(
        from_html(
            "<pre><code class=\"language-rust\">fn main() {\n    let a = 1 &lt; 2;\n}\n</code></pre>\
             <pre>a\n```\nb<br>c</pre>"
        ),
        "```rust\nfn main() {\n    let a = 1 < 2;\n}\n```\n\n````\na\n```\nb\nc\n````"
    );
}

#[test]
fn a_quote_is_its_blocks_each_line_marked() {
    assert_eq!(
        from_html("<blockquote><p>Said:</p><ul><li>one</li></ul></blockquote>"),
        "> Said:\n>\n> - one"
    );
}

#[test]
fn a_simple_table_is_a_pipe_table_its_first_row_the_header() {
    assert_eq!(
        from_html(
            "<table><thead><tr><th>Port</th><th>Depth</th></tr></thead>\
             <tbody><tr><td>Kiel</td><td><b>8</b> m</td></tr>\
             <tr><td>A|B</td><td>1<br>2</td><td>extra</td></tr></tbody></table>"
        ),
        "| Port | Depth |  |\n| --- | --- | --- |\n| Kiel | **8** m |  |\n| A\\|B | 1<br>2 | extra |"
    );
}

#[test]
fn a_line_break_is_a_hard_break_and_none_ends_a_paragraph() {
    assert_eq!(
        from_html("<p>one<br>two<br></p><hr><h2>a<br>b</h2>"),
        "one\\\ntwo\n\n---\n\n## a b"
    );
}

/// What reads as Markdown in the text stays text.
#[test]
fn markdown_in_the_text_is_escaped() {
    assert_eq!(
        from_html(
            "<p># not a heading</p><p>1. not a list</p><p>a *b* _c_ `d` [e] &lt;f&gt; ~g~ \\h &amp;amp;</p>\
             <p>x<br>- y<br>= z</p>"
        ),
        "\\# not a heading\n\n1\\. not a list\n\n\
         a \\*b\\* \\_c\\_ \\`d\\` \\[e\\] \\<f> \\~g\\~ \\\\h \\&amp;\n\n\
         x\\\n\\- y\\\n\\= z"
    );
}

#[test]
fn scripts_styles_and_comments_are_dropped_and_unknown_elements_keep_their_text() {
    assert_eq!(
        from_html(
            "<style>p{}</style><script>x()</script><!-- note --><p>Kept <u>under</u> \
             <sup>2</sup> <font color=\"red\">red</font> <custom-tag>own</custom-tag></p>"
        ),
        "Kept under 2 red own"
    );
}

#[test]
fn nothing_but_whitespace_is_nothing() {
    assert_eq!(from_html("  <p> </p>\n<div>\t</div>"), "");
    assert_eq!(from_html(""), "");
}

/// The fixture component's BERTH-1 description (`knobas-wasm-fixture`'s
/// `tickets::NOTES_HTML`), converted on the host target: the text
/// `knobas-wasm-host`'s `the_sdk_s_converter_turns_a_ticket_s_html_into_markdown_inside_the_component`
/// pins for the same conversion inside the component.
#[test]
fn the_fixture_s_description_converts_on_the_host_as_inside_the_component() {
    assert_eq!(
        from_html(
            "<h2>Damage</h2><p>Panels <strong>3</strong> and <em>4</em> \
             are split; see the <a href=\"https://quay.example/survey/7\">survey</a>.</p>\
             <ul><li>Order panels</li><li>Fit them at <code>low tide</code></li></ul>\
             <blockquote><p>Do not moor at berth 7.</p></blockquote>\
             <table><tr><th>Panel</th><th>State</th></tr><tr><td>3</td><td>split</td></tr></table>\
             <pre><code>torque 120 Nm</code></pre>"
        ),
        "## Damage\n\n\
         Panels **3** and *4* are split; see the [survey](https://quay.example/survey/7).\n\n\
         - Order panels\n- Fit them at `low tide`\n\n\
         > Do not moor at berth 7.\n\n\
         | Panel | State |\n| --- | --- |\n| 3 | split |\n\n\
         ```\ntorque 120 Nm\n```"
    );
}

/// A script address hidden behind whitespace or control characters, which a
/// browser strips from a URL, an entity among them, is still a script
/// address: the link is its text and the image goes.
#[test]
fn a_script_address_split_by_whitespace_or_control_characters_is_still_refused() {
    assert_eq!(
        from_html(
            "<p><a href=\"java&#x09;script:alert(1)\">a</a> \
             <a href=\"&#x01;javascript:alert(1)\">b</a> \
             <a href=\"jav&#10;ascript:alert(1)\"></a>\
             <img src=\"java script:alert(1)\" alt=\"c\"> \
             <a href=\"ja\u{0}vascript:x\">d</a></p>"
        ),
        "a b d"
    );
}

/// What a script or a style holds is no words, inside code too.
#[test]
fn a_script_inside_code_is_dropped_with_its_contents() {
    assert_eq!(
        from_html("<pre>a<script>alert(1)</script>b</pre><p><code>c<style>x</style>d</code></p>"),
        "```\nab\n```\n\n`cd`"
    );
}

/// Quotes inside quotes nest, and a list in a quote in a list stays inside it.
#[test]
fn nested_quotes_nest_their_marks() {
    assert_eq!(
        from_html(
            "<blockquote><p>outer</p><blockquote><p>inner</p><blockquote>deepest</blockquote>\
             </blockquote></blockquote><ul><li><blockquote><p>q</p><ul><li>i</li></ul></blockquote></li></ul>"
        ),
        "> outer\n>\n> > inner\n> >\n> > > deepest\n\n- > q\n  >\n  > - i"
    );
}

/// Entities decode once, and what they decode to is escaped as text is.
#[test]
fn entities_decode_once_and_their_text_is_escaped() {
    assert_eq!(
        from_html(
            "<p>&lt;script&gt;alert(1)&lt;/script&gt; &amp;lt; &#42;x&#42; &#x5B;y&#x5D;</p>"
        ),
        "\\<script>alert(1)\\</script> \\&lt; \\*x\\* \\[y\\]"
    );
}

/// A line starting with a pipe would open a table with the line after it.
#[test]
fn a_pipe_at_a_line_s_start_is_escaped() {
    assert_eq!(from_html("<p>| a |<br>| --- |</p>"), "\\| a |\\\n\\| --- |");
    assert_eq!(
        from_html("<table><tr><th>|x</th><th>a|b</th></tr></table>"),
        "| \\|x | a\\|b |\n| --- | --- |"
    );
}

/// An `ol`'s `start` past what a list marker holds neither overflows nor
/// writes a marker CommonMark would not read as a list.
#[test]
fn a_huge_list_start_is_capped_and_never_overflows() {
    assert_eq!(
        from_html("<ol start=\"18446744073709551615\"><li>a</li><li>b</li></ol>"),
        "999999999. a\n999999999. b"
    );
}
