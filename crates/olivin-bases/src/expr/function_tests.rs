use super::Value;
use super::expr_tests::{Fixture, eq, errors, eval, examples, path};

#[test]
fn number_conversion_and_precision_reject_non_finite_or_out_of_range_values() {
    let vault = Fixture::new();
    let scope = vault.scope();
    examples(
        &scope,
        &[
            ("number(3.5)", "3.5"),
            ("number(' 0B101 ')", "5"),
            ("number('0o17')", "15"),
            ("number('-1.25E+2')", "-125"),
            ("145.round(-1)", "150"),
            ("(-0).toFixed(2)", "'0.00'"),
            ("(-1e22).toFixed(1)", "'-1e+22'"),
        ],
    );
    errors(
        &scope,
        &[
            "number(null)",
            "number('NaN')",
            "number('1e999')",
            "number('0b2')",
            "1.round(-101)",
            "2.toFixed(-1)",
            "1.toFixed(101)",
        ],
    );
}

#[test]
fn invalid_calls_report_errors_even_for_empty_receivers() {
    let vault = Fixture::new();
    errors(
        &vault.scope(),
        &[
            "file.unknown()",
            "project.unknown()",
            "'x'.unknown()",
            "true.unknown()",
            "1.unknown()",
            "date('2024-01-01') + true",
            "if(true)",
            "if(false,1,2,3)",
            "min()",
            "max(1,null)",
            "today(0)",
            "random(1)",
            "link(42)",
            "file(true)",
            "escapeHTML(null)",
            "html([])",
            "image({})",
            "icon(2)",
            "now().format()",
            "now().unknown()",
            "null.isType(1)",
            "null.isTruthy(1)",
            "null.toString(1)",
            "[].reduce(value)",
            "[].map()",
            "[].join(0)",
            "[].unknown()",
            "''.containsAll()",
            "''.repeat(-1)",
            "''.replace(1,2)",
            "{}.keys(1)",
            "{}.unknown()",
            "file.hasTag()",
            "file.hasProperty(false)",
            "file.asLink(1)",
            "project.linksTo()",
            "project.asFile(1)",
            "/a/.matches(1)",
        ],
    );
}

#[test]
fn empty_containers_are_truthy_but_empty_text_zero_and_errors_are_not() {
    let vault = Fixture::new();
    examples(
        &vault.scope(),
        &[
            ("[[],{},'',0,-0,null,'0'].map(value.isTruthy())", "[true,true,false,false,false,false,true]"),
            ("[[],{},'',0,null].map(value.isEmpty())", "[true,true,true,false,true]"),
        ],
    );
    let error = eval(&vault.scope(), "unknown()");
    assert!(!error.truthy());
    assert_eq!(error.type_name(), "error");
    assert!(error.display().contains("unknown"));
}

#[test]
fn cell_display_preserves_object_order_and_distinguishes_renderable_types() {
    let vault = Fixture::new();
    let scope = vault.scope();
    for (source, kind, expected) in [
        ("-0", "number", "0"),
        ("{z: 0, a: '東京', z: 2}", "object", "{z: 2, a: 東京}"),
        ("duration('1y')", "duration", "12M"),
        ("duration('1M') + duration('1m')", "duration", "1M 60s"),
        ("file", "file", "notes/sub/Row.md"),
        ("link('Missing#Part')", "link", "Missing#Part"),
        ("link(external, 'Site')", "url", "Site"),
        ("html('<b>ü</b>')", "html", "<b>ü</b>"),
        ("image(project)", "image", "notes/Project.md"),
        ("icon('star')", "icon", "star"),
        ("/図/yu", "regexp", "/図/uy"),
    ] {
        eq(&scope, &format!("({source}).isType('{kind}')"), Value::Bool(true));
        assert_eq!(eval(&scope, source).display(), expected, "{source}");
    }
}

#[test]
fn unicode_text_methods_use_characters_and_word_boundaries() {
    let vault = Fixture::new();
    examples(
        &vault.scope(),
        &[
            ("'  grüße\\r\\n東京😀  '.trim().reverse()", "'😀京東\\n\\reßürg'"),
            ("'ÜBER'.lower()", "'über'"),
            ("'don’t stop-über'.title()", "'Don’t Stop-Über'"),
            ("'😀東ü'.split('',2)", "['😀','東']"),
            ("'😀東ü'.slice(-8,-1)", "'😀東'"),
            ("'a'.slice(2,0)", "''"),
            ("'😀'.replace('', '-')", "'-😀-'"),
            ("'ü'.repeat(2.9)", "'üü'"),
            ("''.repeat(1e20)", "''"),
            ("'a'.containsAny('b','c') || 'a'.containsAll('a','A')", "false"),
            ("escapeHTML('東京 & 😀')", "'東京 &amp; 😀'"),
        ],
    );
}

#[test]
fn regex_replacements_expand_context_optional_groups_and_literal_dollars() {
    let vault = Fixture::new();
    examples(
        &vault.scope(),
        &[
            (r#"'猫ab犬'.replace(/(a)(b)/, "$$:$`:$&:$':$02:$12:$3")"#, "'猫$:猫:ab:犬:b:a2:$3犬'"),
            ("'b'.replace(/(a)?b/, '<$1>')", "'<>'"),
            ("'b'.replace(/b/, '$x')", "'$x'"),
            ("'aa-aa'.replace(/a/gy,'x')", "'xx-aa'"),
            ("'x/y'.replace(/[/]/,'-')", "'x-y'"),
        ],
    );
}

#[test]
fn long_patterns_and_large_replacements_work() {
    use super::regex::RegexValue;
    // A pattern past the old 4096-byte cap compiles and matches.
    let long = "x".repeat(5_000);
    let re = RegexValue::compile(&long, "").unwrap();
    assert_eq!(re.replace(&long, "-").unwrap(), "-");
    // A replacement past the old one megabyte cap is allowed.
    let re = RegexValue::compile("x", "g").unwrap();
    let large = "a".repeat(1_200_000);
    assert_eq!(re.replace("xx", &large).unwrap(), format!("{large}{large}"));
    // A pattern that cannot compile is still an error, and `$?` stays literal.
    assert!(RegexValue::compile("(", "").is_err());
    assert_eq!(re.replace("x", "$?").unwrap(), "$?");
}

#[test]
fn regex_split_limits_include_missing_capture_slots() {
    let vault = Fixture::new();
    examples(
        &vault.scope(),
        &[
            ("'a,b;c'.split(/(,)|(;)/, 5)", "['a',',',null,'b',null]"),
            ("''.split(/(?:)/)", "[]"),
            ("''.split(/x/)", "['']"),
            ("'a,b'.split(/,/,0)", "[]"),
            ("'😀東'.split(/(?=東)/)", "['😀','東']"),
        ],
    );
}

#[test]
fn list_callbacks_skip_empty_inputs_and_restore_outer_bindings() {
    let vault = Fixture::new();
    examples(
        &vault.scope(),
        &[
            ("[].map(unknown()).filter(unknown())", "[]"),
            ("[3,4].reduce([1].map(acc + value)[0] + value + index, 10)", "20"),
            ("[0,null,1,'',false,2].filter(value)", "[1,2]"),
            ("[1,2].slice(1,-2)", "[]"),
            ("[1,2].slice(-10,99)", "[1,2]"),
            ("[null,true,project].join('|')", "'|true|My project'"),
        ],
    );
}

#[test]
fn list_membership_and_sort_use_structural_equality_not_display_labels() {
    let vault = Fixture::new();
    examples(
        &vault.scope(),
        &[
            ("[project,this,author].unique().join(',')", "'My project'"),
            ("[this,1].containsAll(project,'1')", "false"),
            ("[1,true].containsAny('1',0)", "false"),
            ("[null,{a:2},[1,2],{a:1},[1],[0]].sort()", "[[0],[1],[1,2],{a:1},{a:2},null]"),
            ("[duration('1M'),duration('30d')].sort()", "[duration('30d'),duration('1M')]"),
            ("[{x:[1],y:2},{y:2,x:[1]}].unique().length", "1"),
        ],
    );
}

#[test]
fn links_and_images_use_targets_not_aliases_for_resolution() {
    let vault = Fixture::new();
    examples(
        &vault.scope(),
        &[
            ("file.hasLink(link('[[logo.png|Logo]]'))", "true"),
            ("link('missing').linksTo(file)", "false"),
            ("link(file, 'Row alias').asFile().name", "'Row.md'"),
            ("link(project, 'New').toString()", "'New'"),
            ("image(link('[[missing.png|alt]]')).toString()", "'missing.png'"),
            ("image(file('logo.png')).toString()", "'logo.png'"),
            ("image(link(external,'Site')).toString()", "'https://obsidian.md'"),
            ("link(external, 'Site').startsWith('https:')", "true"),
            ("file.hasTag('#TAG2/SUB')", "true"),
            ("file.hasTag('tag2/s')", "false"),
            ("file('logo.png').inFolder('notes')", "false"),
        ],
    );
}

#[test]
fn global_and_any_functions() {
    let vault = Fixture::new();
    let scope = vault.scope();
    examples(
        &scope,
        &[
            (r#"escapeHTML("<&>\"'")"#, "'&lt;&amp;&gt;&quot;&#39;'"),
            ("date('2025-05-27 12:34:56').hour", "12"),
            ("now() + (duration('1d') * 2)", "date('2025-01-10 12:00:00')"),
            ("(duration('5h') * 2).hours", "10"),
            ("file(link('[[Project]]')) == this", "true"),
            ("file('notes/Project.md') == this", "true"),
            ("file(this) == this", "true"),
            ("file('missing')", "null"),
            ("file('https://obsidian.md')", "null"),
            ("file.inFolder('../notes')", "false"),
            ("'https://obsidian.md'.contains(external)", "true"),
            ("file(external)", "null"),
            ("if(isModified, 'Modified', 'Unmodified')", "'Modified'"),
            ("if(false, unknown())", "null"),
            ("if(false, unknown(), 3)", "3"),
            ("if(true, 3, unknown())", "3"),
            ("link('Project') == this", "true"),
            ("link('Project', 'display').toString()", "'display'"),
            ("link('Project', icon('plus')).toString()", "'plus'"),
            ("link(file.ctime.date().toString()).isType('link')", "true"),
            ("link('https://obsidian.md', 'Obsidian').toString()", "'Obsidian'"),
            ("list('value')", "['value']"),
            ("list([1,2])", "[1,2]"),
            ("list(null)", "[null]"),
            ("max(1,4,2)", "4"),
            ("min(-1,-4,-2)", "-4"),
            ("now().time()", "'12:00:00'"),
            ("today().time()", "'00:00:00'"),
            ("number('3.4')", "3.4"),
            ("number(true)", "1"),
            ("number(false)", "0"),
            ("number('0x20')", "32"),
            ("number(date('1970-01-02 00:00:00.001'))", "86400001"),
            ("(1).isTruthy() && !false.isTruthy() && !''.isTruthy() && !null.isTruthy()", "true"),
            ("'example'.isType('string') && true.isType('boolean')", "true"),
            ("(123).toString()", "'123'"),
            ("null.toString()", "'null'"),
        ],
    );
    eq(&scope, "html('<em>x</em>')", Value::Html("<em>x</em>".into()));
    eq(&scope, "icon('arrow-right')", Value::Icon("arrow-right".into()));
    eq(&scope, "image(note['image-property'])", Value::Image("https://obsidian.md/logo.svg".into()));
    eq(
        &scope,
        "image('https://obsidian.md/images/obsidian-logo-gradient.svg')",
        Value::Image("https://obsidian.md/images/obsidian-logo-gradient.svg".into()),
    );
    assert!(matches!(eval(&scope, "random()"), Value::Number(number) if (0.0..1.0).contains(&number)));
    assert!(matches!(eval(&scope, "number('not a number')"), Value::Error(_)));
}

#[test]
fn date_and_number_methods() {
    let vault = Fixture::new();
    let scope = vault.scope();
    examples(
        &scope,
        &[
            ("date('2025-05-27').format('YYYY-MM-DD')", "'2025-05-27'"),
            ("now().date().format('YYYY-MM-DD HH:mm:ss')", "'2025-01-08 00:00:00'"),
            ("date('2025-12-31 23:59:59').time()", "'23:59:59'"),
            ("file.mtime.relative()", "'3 days ago'"),
            ("(now() + '1h').relative()", "'in an hour'"),
            ("now().isEmpty()", "false"),
            ("[now().year, now().month, now().day, now().hour, now().minute, now().second]", "[2025,1,8,12,0,0]"),
            ("date('2025-05-27T01:02:03.4').millisecond", "400"),
            ("(-5).abs()", "5"),
            ("(2.1).ceil()", "3"),
            ("(2.9).floor()", "2"),
            ("(5).isEmpty()", "false"),
            ("(2.5).round()", "3"),
            ("(2.3333).round(2)", "2.33"),
            ("(-2.5).round()", "-2"),
            ("(3.14159).toFixed(2)", "'3.14'"),
            ("(2.5).toFixed(0)", "'3'"),
            ("(-2.25).toFixed(1)", "'-2.3'"),
            ("(2.75).toFixed(1)", "'2.8'"),
            ("(1e21).toFixed(2)", "'1e+21'"),
            ("(5).toFixed(2)", "'5.00'"),
            ("missing.isEmpty()", "true"),
        ],
    );
}

#[test]
fn text_url_and_regex_methods() {
    let vault = Fixture::new();
    let scope = vault.scope();
    examples(
        &scope,
        &[
            ("'hello'.contains('ell')", "true"),
            ("'hello'.containsAll('h','e')", "true"),
            ("'hello'.containsAny('x','y','e')", "true"),
            ("'hello'.endsWith('lo')", "true"),
            ("'Hello world'.isEmpty()", "false"),
            ("''.isEmpty()", "true"),
            ("'HeLLo'.lower()", "'hello'"),
            ("'a:b:c:d'.replace(/:/, '-')", "'a-b:c:d'"),
            ("'a:b:c:d'.replace(/:/g, '-')", "'a-b-c-d'"),
            ("'a:b:c:d'.replace(':', '-')", "'a-b-c-d'"),
            (r#""John Smith".replace(/(\w+) (\w+)/, "$2, $1")"#, "'Smith, John'"),
            ("'John Smith'.replace(/(John)/, '$1st')", "'Johnst Smith'"),
            ("'123'.repeat(2)", "'123123'"),
            ("'hello'.reverse()", "'olleh'"),
            ("'hello'.slice(1, 4)", "'ell'"),
            ("'hello'.slice(-2)", "'lo'"),
            ("'a,b,c,d'.split(',',3)", "['a','b','c']"),
            ("'a,b,c,d'.split(/,/,3)", "['a','b','c']"),
            ("'a,b'.split(/(,)/)", "['a',',','b']"),
            ("'ab'.split(/(?:)/)", "['a','b']"),
            ("'hello'.startsWith('he')", "true"),
            ("'hello world'.title()", "'Hello World'"),
            ("'  hi  '.trim()", "'hi'"),
            ("'hello'.length", "5"),
            ("external.startsWith('https://')", "true"),
            ("external.length", "19"),
            ("/abc/.matches('abcde')", "true"),
            (r"/^(a)\1$/i.matches('AA')", "true"),
            (r"/b\/c/.matches('ab/c')", "true"),
            ("/abc/y.matches('aabc')", "false"),
            ("/^b$/m.matches('a\\nb\\nc')", "true"),
            ("/a.b/s.matches('a\\nb')", "true"),
        ],
    );
    assert!(matches!(eval(&scope, "external.asFile()"), Value::Error(_)));
}

#[test]
fn list_methods() {
    let vault = Fixture::new();
    let scope = vault.scope();
    examples(
        &scope,
        &[
            ("[1,2,3].contains(2)", "true"),
            ("[1,2,3].containsAll(2,3)", "true"),
            ("[1,2,3].containsAny(3,4)", "true"),
            ("[1,2,3,4].filter(value > 2)", "[3,4]"),
            ("[1,[2,3]].flat()", "[1,2,3]"),
            ("[[[1]]].flat()", "[[1]]"),
            ("[1,2,3].isEmpty()", "false"),
            ("[].isEmpty()", "true"),
            ("[1,2,3].join(',')", "'1,2,3'"),
            ("[1,2,3,4].map(value + 1)", "[2,3,4,5]"),
            ("[1,2,3].reduce(acc + value, 0)", "6"),
            ("[].reduce(acc + value, 7)", "7"),
            ("[1,2,3].reverse()", "[3,2,1]"),
            ("[1,2,3,4].slice(1,3)", "[2,3]"),
            ("[1,2,3,4].slice(-2)", "[3,4]"),
            ("[3,1,2].sort()", "[1,2,3]"),
            ("['c','a','b'].sort()", "['a','b','c']"),
            ("[1,2,2,3].unique()", "[1,2,3]"),
            ("[2,1,2,3].unique()", "[2,1,3]"),
            ("[1,2,3].mean()", "2"),
            ("[null,true].mean()", "null"),
            ("[1,2,3].length", "3"),
        ],
    );
}

#[test]
fn link_file_and_object_methods() {
    let vault = Fixture::new();
    let scope = vault.scope();
    eq(&scope, "link('[[Project]]').asFile()", Value::File(path("notes/Project.md")));
    examples(
        &scope,
        &[
            ("link('missing').asFile()", "null"),
            ("link('Row').linksTo(this.file)", "true"),
            ("link('Project').linksTo(file)", "false"),
            ("file.asLink() == file", "true"),
            ("file.asLink('caption').toString()", "'caption'"),
            ("file.hasLink(this)", "true"),
            ("file.hasLink('Project')", "true"),
            ("this.hasLink(file)", "false"),
            ("file.hasProperty('price')", "true"),
            ("file.hasProperty('missing')", "false"),
            ("file.hasTag('tag1', 'tag2')", "true"),
            ("file.hasTag('#TAG2')", "true"),
            ("file.hasTag('tag')", "false"),
            ("file.inFolder('notes')", "true"),
            ("file.inFolder('note')", "false"),
            ("file.inFolder('/')", "true"),
            ("file('logo.png').properties.isEmpty()", "true"),
            ("file.properties.isEmpty()", "false"),
            ("{b: 1, a: 2}.keys()", "['b','a']"),
            ("{b: 1, a: 2}.values()", "[1,2]"),
        ],
    );
}
