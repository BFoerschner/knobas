use super::from_html;

#[test]
fn a_link_address_with_spaces_or_brackets_is_encoded_and_a_script_link_is_its_text() {
    assert_eq!(
        from_html(
            "<p><a href=\"/a b(1)\">x</a> <a href=\"javascript:alert(1)\">y</a> <a>z</a></p>"
        ),
        "[x](/a%20b%281%29) y z"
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
