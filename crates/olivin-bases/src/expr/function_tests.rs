use super::Value;
use super::expr_tests::{Fixture, eq, eval, examples, path};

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
