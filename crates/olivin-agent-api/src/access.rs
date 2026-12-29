use icu_normalizer::ComposingNormalizerBorrowed;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ErrorCode};
use crate::methods::{Access, has_group, method as lookup_method};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Otherwise {
    #[default]
    Deny,
    Ask,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub name: String,
    pub token: String,
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub ask: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
    #[serde(default)]
    pub otherwise: Otherwise,
}

impl Profile {
    pub fn decide(&self, method: &str, resource: Option<&str>) -> Decision {
        if self.denied_by_rule(method, resource) {
            return Decision::Deny;
        }
        // Existing broad permissions must not silently acquire browser data or upload privileges.
        if matches!(
            method,
            "web.downloads"
                | "web.cancelDownload"
                | "web.upload"
                | "web.eval"
                | "web.screenshot"
                | "web.cookies"
                | "web.deleteCookie"
        ) && !self.allow.iter().chain(&self.ask).any(|rule| explicit_scoped_rule_matches(rule, method, resource))
        {
            return Decision::Deny;
        }
        if self.ask.iter().any(|rule| rule_matches(rule, method, resource)) {
            return Decision::Ask;
        }
        if self.allow.iter().any(|rule| rule_matches(rule, method, resource)) {
            return Decision::Allow;
        }
        match self.otherwise {
            Otherwise::Deny => Decision::Deny,
            Otherwise::Ask => Decision::Ask,
        }
    }

    /// True when a rule of `deny` matches the call: no rule in `allow` can open it.
    pub fn denied_by_rule(&self, method: &str, resource: Option<&str>) -> bool {
        self.deny.iter().any(|rule| rule_matches(rule, method, resource))
    }

    /// Why the server does not take this profile: an empty name, a token shorter than 32 characters,
    /// a rule that `check_rule` refuses. `None` for a good profile.
    pub fn problem(&self) -> Option<String> {
        if self.name.trim().is_empty() {
            return Some("Profile name must not be empty.".to_string());
        }
        if self.token.chars().count() < 32 {
            return Some("Profile token must be at least 32 characters long.".to_string());
        }
        for rule in self.allow.iter().chain(&self.ask).chain(&self.deny) {
            if let Err(problem) = check_rule(rule) {
                return Some(problem);
            }
        }
        None
    }
}

/// The rule that allows exactly this call: `files.write(Projects/x.md)`; without a resource `workspace.tabs`.
/// `*`, `?` and `\` of the resource are written with a `\` in front, so the rule matches this one resource and no
/// other: for the resource `**` it is `files.delete(\*\*)`. An agent cannot get a wide rule out of an `Ask`.
pub fn rule_for(method: &str, resource: Option<&str>) -> String {
    match resource {
        Some(resource) => {
            let mut escaped = String::with_capacity(resource.len());
            for ch in resource.chars() {
                if matches!(ch, '*' | '?' | '\\') {
                    escaped.push('\\');
                }
                escaped.push(ch);
            }
            format!("{method}({escaped})")
        }
        None => method.to_string(),
    }
}

/// The `permission_denied` error of a call that `decide` does not allow. `denied_by_rule` is true: the message is
/// "a deny rule of the profile refuses <method>" and `needs` is `None`, because a new rule would change nothing.
/// Else: "permission denied for <method>" with `needs` = `rule_for(method, resource)`.
pub fn refusal(profile: &Profile, method: &str, resource: Option<&str>) -> ApiError {
    if profile.denied_by_rule(method, resource) {
        ApiError::new(ErrorCode::PermissionDenied, format!("a deny rule of the profile refuses {method}"))
    } else {
        ApiError::permission_denied(format!("permission denied for {method}"), rule_for(method, resource))
    }
}

/// `Err` with one sentence for the user when `rule` is not a rule.
pub fn check_rule(rule: &str) -> Result<(), String> {
    parse_rule(rule).map(|_| ())
}

#[derive(Clone, Copy)]
enum MethodMatcher<'a> {
    All,
    Class(Access),
    Group(&'a str),
    Exact(&'a str),
}

struct ParsedRule<'a> {
    methods: MethodMatcher<'a>,
    glob: Option<&'a str>,
}

fn parse_rule(rule: &str) -> Result<ParsedRule<'_>, String> {
    let (methods_part, glob) = match rule.split_once('(') {
        Some((head, rest)) => {
            let Some(glob) = rest.strip_suffix(')') else {
                return Err(format!("Rule '{rule}' must end with ')' and have nothing after it."));
            };
            if glob.is_empty() {
                return Err(format!("Rule '{rule}' has an empty glob."));
            }
            (head, Some(glob))
        }
        None => (rule, None),
    };

    let methods = if methods_part == "*" {
        MethodMatcher::All
    } else if methods_part.starts_with('@') {
        let Some(class) = Access::from_class_tag(methods_part) else {
            return Err(format!("Unknown access class '{methods_part}' in rule '{rule}'."));
        };
        MethodMatcher::Class(class)
    } else if let Some(group) = methods_part.strip_suffix(".*") {
        if !has_group(group) {
            return Err(format!("Unknown method group '{group}' in rule '{rule}'."));
        }
        MethodMatcher::Group(group)
    } else {
        if lookup_method(methods_part).is_none() {
            return Err(format!("Unknown method '{methods_part}' in rule '{rule}'."));
        }
        MethodMatcher::Exact(methods_part)
    };

    Ok(ParsedRule { methods, glob })
}

fn explicit_scoped_rule_matches(rule: &str, method: &str, resource: Option<&str>) -> bool {
    let Ok(parsed) = parse_rule(rule) else { return false };
    matches!(parsed.methods, MethodMatcher::Exact(name) if name == method)
        && parsed.glob.is_some()
        && rule_matches(rule, method, resource)
}

fn rule_matches(rule: &str, method: &str, resource: Option<&str>) -> bool {
    let Ok(parsed) = parse_rule(rule) else {
        return false;
    };
    let method_ok = match parsed.methods {
        MethodMatcher::All => true,
        MethodMatcher::Class(class) => lookup_method(method).is_some_and(|entry| entry.access == class),
        MethodMatcher::Group(group) => method.split_once('.').is_some_and(|(g, _)| g == group),
        MethodMatcher::Exact(name) => method == name,
    };
    if !method_ok {
        return false;
    }
    match parsed.glob {
        None => true,
        Some(glob) => resource.is_some_and(|value| glob_matches(glob, value)),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum GlobToken {
    Any,
    Star,
    One,
    Char(char),
}

fn tokenize_glob(pattern: &str) -> Vec<GlobToken> {
    let mut tokens = Vec::new();
    let mut chars = pattern.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => match chars.next() {
                Some(escaped) => tokens.push(GlobToken::Char(escaped)),
                None => tokens.push(GlobToken::Char('\\')),
            },
            '*' if chars.peek() == Some(&'*') => {
                chars.next();
                tokens.push(GlobToken::Any);
            }
            '*' => tokens.push(GlobToken::Star),
            '?' => tokens.push(GlobToken::One),
            other => tokens.push(GlobToken::Char(other)),
        }
    }
    tokens
}

fn normalize_for_glob(text: &str) -> String {
    let nfc = ComposingNormalizerBorrowed::new_nfc();
    nfc.normalize(text).to_lowercase()
}

fn glob_matches(pattern: &str, value: &str) -> bool {
    let pat_norm = normalize_for_glob(pattern);
    let val_chars: Vec<char> = normalize_for_glob(value).chars().collect();
    let tokens = tokenize_glob(&pat_norm);
    if match_tokens(&tokens, &val_chars) {
        return true;
    }
    let mut slice = tokens.as_slice();
    while let Some(prefix) = slice.strip_suffix(&[GlobToken::Char('/'), GlobToken::Any]) {
        if match_tokens(prefix, &val_chars) {
            return true;
        }
        slice = prefix;
    }
    false
}

fn match_tokens(tokens: &[GlobToken], value: &[char]) -> bool {
    let mut dp = vec![false; value.len() + 1];
    if let Some(first) = dp.first_mut() {
        *first = true;
    }
    for &token in tokens {
        match token {
            GlobToken::Any => {
                let mut seen = false;
                for cell in &mut dp {
                    seen |= *cell;
                    *cell = seen;
                }
            }
            GlobToken::Star => {
                let mut next = Vec::with_capacity(dp.len());
                let mut active = dp.first().copied().unwrap_or(false);
                next.push(active);
                for (&ch, &prev_next) in value.iter().zip(dp.iter().skip(1)) {
                    active = if ch == '/' { prev_next } else { active || prev_next };
                    next.push(active);
                }
                dp = next;
            }
            GlobToken::One => {
                let mut next = Vec::with_capacity(dp.len());
                next.push(false);
                for (&ch, &prev) in value.iter().zip(dp.iter()) {
                    next.push(prev && ch != '/');
                }
                dp = next;
            }
            GlobToken::Char(expected) => {
                let mut next = Vec::with_capacity(dp.len());
                next.push(false);
                for (&ch, &prev) in value.iter().zip(dp.iter()) {
                    next.push(prev && ch == expected);
                }
                dp = next;
            }
        }
    }
    dp.last().copied().unwrap_or(false)
}
