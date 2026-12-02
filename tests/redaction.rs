//! How well does the privacy check catch secrets, and how often does it remove
//! something harmless?
//!
//! Fake secrets and personal data of 19 kinds are planted in realistic log lines (several
//! surroundings per kind, several random values each), together with values
//! that must survive because they help debugging. A secret counts as caught when
//! its value no longer appears after `guard::redact`.
//!
//! Some surroundings are known to be hard for pattern matching. They are in the
//! set on purpose, so the published numbers are honest, and the floors below
//! stop them getting worse.
//!
//! Secrets are built at run time from a seeded generator, so no real-looking
//! credential is stored in the repository.
//!
//! Set KOMP_REDACTION_JSON=path to write the results for the website.

use komp::guard;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn from(&mut self, alphabet: &str, len: usize) -> String {
        let chars: Vec<char> = alphabet.chars().collect();
        (0..len).map(|_| chars[self.below(chars.len() as u64) as usize]).collect()
    }
}

const UPPER_DIGITS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const ALNUM: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
const B64URL: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
const DIGITS: &str = "0123456789";
const HEX: &str = "0123456789abcdef";

/// A card number that passes the Luhn check.
fn card(rng: &mut Rng, prefix: &str) -> String {
    let mut digits: Vec<u32> = prefix.chars().map(|c| c.to_digit(10).unwrap()).collect();
    while digits.len() < 15 {
        digits.push(rng.below(10) as u32);
    }
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, &d)| if i % 2 == 0 { if d * 2 > 9 { d * 2 - 9 } else { d * 2 } } else { d })
        .sum();
    digits.push((10 - sum % 10) % 10);
    digits.iter().map(|d| char::from_digit(*d, 10).unwrap()).collect()
}

fn public_ip(rng: &mut Rng) -> String {
    // Avoid private, loopback, link-local and documentation ranges.
    let first = [23, 34, 45, 52, 66, 81, 91, 104, 142, 151, 185, 203][rng.below(12) as usize];
    format!("{first}.{}.{}.{}", rng.below(256), rng.below(256), 1 + rng.below(254))
}

struct Kind {
    name: &'static str,
    group: &'static str,
    make: fn(&mut Rng) -> String,
    /// `{}` marks where the value goes.
    contexts: &'static [&'static str],
}

fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            name: "AWS access key",
            group: "secret",
            make: |r| ["AK", "IA"].concat() + &r.from(UPPER_DIGITS, 16),
            contexts: &[
                "2026-11-18T10:00:01Z INFO s3 upload with key {} ok",
                "level=warn msg=\"assuming role\" access_key_id={}",
                r#"{"level":"info","msg":"sts","credentials":{"AccessKeyId":"{}"}}"#,
            ],
        },
        Kind {
            name: "GitHub token",
            group: "secret",
            make: |r| ["gh", "p_"].concat() + &r.from(ALNUM, 36),
            contexts: &[
                "2026-11-18T10:00:01Z ERROR clone failed for https://{}@github.com/acme/api.git",
                "INFO using token {} for the release",
                "env GITHUB_TOKEN={} exported",
            ],
        },
        Kind {
            name: "Slack token",
            group: "secret",
            make: |r| {
                format!("{}-{}-{}-{}", ["xo", "xb"].concat(), r.from(DIGITS, 12), r.from(DIGITS, 13), r.from(ALNUM, 24))
            },
            contexts: &["WARN slack notify failed token={}", "posting alert with {} to #oncall"],
        },
        Kind {
            name: "Stripe key",
            group: "secret",
            make: |r| ["sk", "_live_"].concat() + &r.from(ALNUM, 24),
            contexts: &["ERROR stripe auth failed for {}", r#"{"level":"error","msg":"charge","key":"{}"}"#],
        },
        Kind {
            name: "AI provider API key",
            group: "secret",
            make: |r| ["sk", "-ant-api03-"].concat() + &r.from(B64URL, 40),
            contexts: &["INFO client configured with {}", "x-api-key: {}", "ANTHROPIC_API_KEY={}"],
        },
        Kind {
            name: "Google API key",
            group: "secret",
            make: |r| ["AI", "za"].concat() + &r.from(B64URL, 35),
            contexts: &["GET /maps/api/geocode/json?address=x&key={} 200", "INFO maps key {} loaded"],
        },
        Kind {
            name: "npm token",
            group: "secret",
            make: |r| ["np", "m_"].concat() + &r.from(ALNUM, 36),
            contexts: &["npm ERR! 401 Unauthorized token {}", "//registry.npmjs.org/:_authToken={}"],
        },
        Kind {
            name: "JWT",
            group: "secret",
            make: |r| format!("eyJ{}.eyJ{}.{}", r.from(B64URL, 30), r.from(B64URL, 60), r.from(B64URL, 43)),
            contexts: &[
                "WARN token expired: {}",
                r#"{"level":"debug","msg":"session","jwt":"{}"}"#,
                "GET /callback?id_token={} 302",
            ],
        },
        Kind {
            name: "Bearer token",
            group: "secret",
            make: |r| r.from(ALNUM, 40),
            contexts: &[
                "DEBUG request headers: Authorization: Bearer {}",
                r#"{"headers":{"authorization":"Bearer {}"},"msg":"proxy"}"#,
                "curl -H 'Authorization: Bearer {}' https://api.internal/v1",
            ],
        },
        Kind {
            name: "Password",
            group: "secret",
            make: |r| r.from(ALNUM, 14),
            contexts: &[
                "ERROR login failed password={} user=alice",
                "db_password: {}",
                r#"{"level":"error","msg":"auth","password":"{}"}"#,
                "DEBUG connecting with --password {}",
                "WARN user alice typed {} as their username",
            ],
        },
        Kind {
            name: "Credentials in a URL",
            group: "secret",
            make: |r| r.from(ALNUM, 16),
            contexts: &[
                "ERROR could not connect to postgres://app:{}@db.internal:5432/orders",
                "INFO broker amqp://guest:{}@rabbit:5672/ connected",
                "redis://default:{}@cache:6379 timeout",
            ],
        },
        Kind {
            name: "Private key",
            group: "secret",
            make: |r| r.from(B64URL, 64),
            contexts: &["-----BEGIN RSA PRIVATE KEY-----\n{}\n-----END RSA PRIVATE KEY-----"],
        },
        Kind {
            name: "Session cookie",
            group: "secret",
            make: |r| r.from(HEX, 32),
            contexts: &["DEBUG Cookie: sessionid={}; theme=dark", "Set-Cookie: sid={}; HttpOnly"],
        },
        Kind {
            name: "Generic API key",
            group: "secret",
            make: |r| r.from(HEX, 32),
            contexts: &["X-Api-Key: {}", "api_key={} rejected", r#"{"apiKey":"{}","msg":"quota"}"#, "client_secret={}"],
        },
        Kind {
            name: "Email address",
            group: "personal",
            make: |r| format!("{}.{}@{}.com", r.from("abcdefghij", 6), r.from("klmnopqrst", 5), r.from("uvwxyz", 7)),
            contexts: &["INFO password reset sent to {}", r#"{"msg":"signup","email":"{}"}"#],
        },
        Kind {
            name: "Card number",
            group: "personal",
            make: |r| {
                let prefix = ["4", "51", "37"][r.below(3) as usize];
                card(r, prefix)
            },
            contexts: &["ERROR charge declined card={}", "WARN fraud check on {}"],
        },
        Kind {
            name: "Public IP address",
            group: "personal",
            make: public_ip,
            contexts: &["GET /login from {} 401", "sshd[42]: Failed password for root from {} port 22"],
        },
        Kind {
            name: "Phone number",
            group: "personal",
            make: |r| format!("+1{}", r.from(DIGITS, 10)),
            contexts: &["INFO sms sent to {}", r#"{"msg":"otp","phone":"{}"}"#],
        },
        Kind {
            name: "US social security number",
            group: "personal",
            make: |r| format!("{}-{}-{}", 100 + r.below(800), 10 + r.below(89), 1000 + r.below(8999)),
            contexts: &["WARN kyc mismatch ssn {}"],
        },
    ]
}

/// Values that help debugging and must come through unchanged.
fn harmless(rng: &mut Rng) -> Vec<(&'static str, String, String)> {
    let mut out = Vec::new();
    let mut add = |name: &'static str, value: String, line: String| out.push((name, value, line));
    let private = format!("10.{}.{}.{}", rng.below(256), rng.below(256), 1 + rng.below(254));
    add("private IP", private.clone(), format!("ERROR dial tcp {private}:5432: connection refused"));
    let home = format!("192.168.{}.{}", rng.below(256), 1 + rng.below(254));
    add("private IP", home.clone(), format!("WARN gateway {home} unreachable"));
    let uuid = format!(
        "{}-{}-4{}-a{}-{}",
        rng.from(HEX, 8),
        rng.from(HEX, 4),
        rng.from(HEX, 3),
        rng.from(HEX, 3),
        rng.from(HEX, 12)
    );
    add("request id", uuid.clone(), format!("INFO request_id={uuid} done in 12ms"));
    let sha = rng.from(HEX, 40);
    add("commit hash", sha.clone(), format!("INFO deployed commit {sha}"));
    let pod =
        format!("api-{}-{}", rng.from("bcdfghjklmnpqrstvwxz2456789", 10), rng.from("bcdfghjklmnpqrstvwxz2456789", 5));
    add("pod name", pod.clone(), format!("Warning BackOff pod/{pod} Back-off restarting failed container"));
    let trace = rng.from(HEX, 32);
    add("trace id", trace.clone(), format!("{{\"level\":\"error\",\"msg\":\"timeout\",\"trace_id\":\"{trace}\"}}"));
    let ms = format!("{}ms", rng.below(5000));
    add("duration", ms.clone(), format!("INFO GET /health 200 {ms}"));
    let port = format!(":{}", 1024 + rng.below(60000));
    add("port", port.clone(), format!("INFO listening on 0.0.0.0{port}"));
    let version = format!("v{}.{}.{}", rng.below(5), rng.below(30), rng.below(20));
    add("version", version.clone(), format!("INFO starting orders {version}"));
    let path = format!("/app/src/billing/charge.js:{}:{}", rng.below(300), rng.below(80));
    add("stack frame", path.clone(), format!("    at chargeCustomer ({path})"));
    let tokens = format!("tokens_used={}", rng.below(9000));
    add("token count", tokens.clone(), format!("INFO completion finished {tokens}"));
    let status = format!("{}", [200, 404, 500, 503][rng.below(4) as usize]);
    add("HTTP status", format!("status={status}"), format!("INFO GET /api/orders status={status}"));
    out
}

const VALUES_PER_CONTEXT: usize = 8;

#[test]
fn redaction_catch_rate() {
    let mut rng = Rng(0x5EED_CAFE_F00D_0001);
    let mut rows = Vec::new();
    let (mut planted, mut caught) = (0usize, 0usize);
    let mut misses: Vec<String> = Vec::new();

    for kind in kinds() {
        let (mut n, mut ok) = (0usize, 0usize);
        for context in kind.contexts {
            for _ in 0..VALUES_PER_CONTEXT {
                let value = (kind.make)(&mut rng);
                let line = context.replace("{}", &value);
                let out = guard::redact(&line).text;
                n += 1;
                if out.contains(&value) {
                    if !misses.iter().any(|m| m.starts_with(kind.name) && m.contains(context)) {
                        misses.push(format!("{}: {}", kind.name, context));
                    }
                } else {
                    ok += 1;
                }
            }
        }
        planted += n;
        caught += ok;
        rows.push((kind.name, kind.group, n, ok));
    }

    let (mut kept_total, mut kept) = (0usize, 0usize);
    let mut harmful: Vec<String> = Vec::new();
    let mut harmless_rows: Vec<(&str, usize, usize)> = Vec::new();
    for _ in 0..VALUES_PER_CONTEXT * 4 {
        for (name, value, line) in harmless(&mut rng) {
            kept_total += 1;
            let out = guard::redact(&line).text;
            let survived = out.contains(&value);
            kept += survived as usize;
            match harmless_rows.iter_mut().find(|r| r.0 == name) {
                Some(row) => {
                    row.1 += 1;
                    row.2 += survived as usize;
                }
                None => harmless_rows.push((name, 1, survived as usize)),
            }
            if !survived && !harmful.iter().any(|h| h.starts_with(name)) {
                harmful.push(format!("{name}: {line} → {out}"));
            }
        }
    }

    println!("{:<28} {:>8}", "kind", "caught");
    for (name, _, n, ok) in &rows {
        println!("{name:<28} {ok:>3}/{n:<3}");
    }
    println!("all secrets and personal data: {caught}/{planted}");
    for m in &misses {
        println!("  missed: {m}");
    }
    println!("harmless values kept: {kept}/{kept_total}");
    for h in &harmful {
        println!("  removed: {h}");
    }

    if let Ok(path) = std::env::var("KOMP_REDACTION_JSON") {
        let json = serde_json::json!({
            "komp": env!("CARGO_PKG_VERSION"),
            "planted": planted,
            "caught": caught,
            "harmless": kept_total,
            "harmlessKept": kept,
            "kinds": rows.iter().map(|(name, group, n, ok)| serde_json::json!({
                "name": name, "group": group, "planted": n, "caught": ok,
            })).collect::<Vec<_>>(),
            "harmlessKinds": harmless_rows.iter().map(|(name, n, ok)| serde_json::json!({
                "name": name, "total": n, "kept": ok,
            })).collect::<Vec<_>>(),
            "misses": misses,
        });
        std::fs::write(path, serde_json::to_string_pretty(&json).unwrap() + "\n").unwrap();
    }

    // Floors: the current results, so a change that makes the check worse fails.
    let rate = caught as f64 / planted as f64;
    assert!(rate >= FLOOR_CAUGHT, "catch rate fell to {:.1}%", rate * 100.0);
    let kept_rate = kept as f64 / kept_total as f64;
    assert!(kept_rate >= FLOOR_KEPT, "harmless values kept fell to {:.1}%", kept_rate * 100.0);
}

const FLOOR_CAUGHT: f64 = 0.97;
const FLOOR_KEPT: f64 = 1.0;
