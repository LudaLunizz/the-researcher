// node --test test/   (Node 22.13+; the D1 stand-in is node:sqlite running the real schema.sql)
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { test } from "node:test";

import worker, { badgeSvg, short } from "../src/index.js";
import { DAY_LOADS_MAX, MAX_IDS, MAX_LOADS, parsePayload, recordError, rowHash } from "../src/validate.js";

const NOW = Date.UTC(2026, 10, 16, 12);
Date.now = () => NOW; // the Worker checks days against now: pin it so the fixed test days stay valid
const record = (over = {}) => ({
  chars: 69652,
  day: "2026-11-16",
  docs: 7,
  fmt: { html: 4, md: 3, pdf: 0, txt: 0 },
  id: "7d75b3c23f2e4970",
  lib_chars: 2239282,
  lib_docs: 114,
  raw: 69655,
  src_bytes: 113432,
  tk: 2400,
  v: 1,
  ...over,
});
/** A version 2 record: `fmt` has chats too, `fmt_chars` is the loaded characters per format. */
const record2 = (over = {}) => ({
  ...record(),
  v: 2,
  fmt: { chat: 0, html: 4, md: 3, pdf: 0, txt: 0 },
  fmt_chars: { chat: 0, html: 40000, md: 29652, pdf: 0, txt: 0 }, // adds up to chars (69652)
  ...over,
});
/** A version 3 record: `vs_chars` = the same characters, counted against the format read before. */
const record3 = (over = {}) => ({
  ...record2(),
  v: 3,
  vs_chars: { chat: 0, html: 0, md: 29652, pdf: 40000, txt: 0 }, // the 4 HTML reports also exist as PDF
  ...over,
});
const payload = (...loads) => ({ schema: 1, loads: loads.length ? loads : [record()] });
/** What `researcher --usage-send` sends: schema 2, every record numbered by its log line. */
const sent = (...loads) => ({ schema: 2, loads: loads.map((r, i) => ({ ...r, seq: r.seq ?? i + 1 })) });

/** The few D1 calls the Worker uses, on an in-memory SQLite with the real schema. */
function fakeD1() {
  const db = new DatabaseSync(":memory:");
  db.exec(readFileSync(new URL("../schema.sql", import.meta.url), "utf8"));
  const make = (sql) => ({
    sql,
    args: [],
    bind(...a) {
      this.args = a;
      return this;
    },
    async first() {
      return db.prepare(sql).get(...this.args) ?? null;
    },
  });
  return {
    db,
    prepare: make,
    async batch(stmts) {
      return stmts.map((s) => ({ meta: { changes: Number(db.prepare(s.sql).run(...s.args).changes) } }));
    },
  };
}

const post = (body, env, headers = {}) =>
  worker.fetch(
    new Request("https://x.test/v1/usage", {
      method: "POST",
      headers: { "content-type": "application/json", ...headers },
      body: typeof body === "string" ? body : JSON.stringify(body),
    }),
    env,
  );

test("a real export record is accepted", () => {
  assert.equal(recordError(record(), NOW), null);
  const { rows, error } = parsePayload(payload(), NOW);
  assert.equal(error, undefined);
  assert.equal(rows[0].md, 3);
});

test("anything outside the whitelist is refused", () => {
  const bad = [
    record({ title: "My research" }),
    record({ path: "/home/me/x.html" }),
    record({ id: "not-an-id-at-all!" }),
    record({ id: "7D75B3C23F2E4970" }),
    record({ day: "2026-13-40" }),
    record({ day: "2025-12-31" }),
    record({ day: "2027-06-01" }),
    record({ docs: 8 }), // fmt must add up
    record({ fmt: { html: 4, md: 3, pdf: 0 } }),
    record({ fmt: { html: 4, md: 3, pdf: 0, txt: 0, other: 1 } }),
    record({ chars: -1 }),
    record({ chars: 1.5 }),
    record({ raw: "69655" }),
    record({ tk: 0 }),
    record({ tk: 1, raw: 1e9, lib_chars: 1e8 }), // would add a billion tokens per record
    record({ tk: 2300 }), // only the app's own 2400 is taken
    record({ tk: 4800 }),
    record({ lib_chars: 2e9 }),
    record({ lib_chars: 300_000_000 }), // a library no one has
    record({ lib_chars: 60_000_000, lib_docs: 1000 }), // over 50 million
    record({ lib_chars: 3_000_001, lib_docs: 1 }), // more than a document has
    record({ v: 2 }),
  ];
  for (const rec of bad) assert.notEqual(recordError(rec, NOW), null, JSON.stringify(rec));
  assert.ok(parsePayload({ schema: 1, loads: [], extra: 1 }, NOW).error);
  assert.ok(parsePayload({ schema: 2, loads: [record()] }, NOW).error);
  assert.ok(parsePayload({ schema: 1, loads: [] }, NOW).error);
  assert.ok(parsePayload({ schema: 1, loads: Array(MAX_LOADS + 1).fill(record()) }, NOW).error);
});

test("schema 2 needs a seq on every record, schema 1 allows none", () => {
  assert.equal(parsePayload(sent(record()), NOW).error, undefined);
  assert.equal(parsePayload(sent(record()), NOW).rows[0].seq, 1);
  assert.equal(parsePayload(payload(), NOW).rows[0].seq, null);
  assert.ok(parsePayload({ schema: 2, loads: [record()] }, NOW).error); // no seq
  assert.ok(parsePayload({ schema: 1, loads: [record({ seq: 1 })] }, NOW).error); // seq in schema 1
  for (const seq of [0, -1, 1.5, "3", null, 1_000_000_001]) {
    assert.ok(parsePayload({ schema: 2, loads: [record({ seq })] }, NOW).error, String(seq));
  }
  assert.ok(parsePayload({ schema: 3, loads: [record({ seq: 1 })] }, NOW).error);
});

test("schema 1 rows keep the hash they had before seq existed", async () => {
  const { rows } = parsePayload(payload(), NOW);
  const old = createHash("sha256")
    .update("7d75b3c23f2e4970|2026-11-16|7|0|4|3|0|113432|69655|69652|114|2239282|2400")
    .digest("hex");
  assert.equal(await rowHash(rows[0]), old);
  assert.notEqual(await rowHash(parsePayload(sent(record()), NOW).rows[0]), old);
});

test("two identical loads with their own seq are both kept; a resend is stored once", async () => {
  const env = { DB: fakeD1() };
  let res = await post(sent(record(), record()), env);
  assert.deepEqual(await res.json(), { ok: true, received: 2, new: 2, capped: 0 });
  res = await post(sent(record(), record()), env);
  assert.deepEqual(await res.json(), { ok: true, received: 2, new: 0, capped: 0 });
  res = await post(sent(record({ seq: 3 })), env);
  assert.deepEqual(await res.json(), { ok: true, received: 1, new: 1, capped: 0 });
  assert.equal(env.DB.db.prepare("SELECT COUNT(*) AS n FROM loads").get().n, 3);
});

test("POST stores records and the same record twice is stored once", async () => {
  const env = { DB: fakeD1() };
  let res = await post(payload(record(), record({ chars: 100, raw: 120 })), env);
  assert.equal(res.status, 200);
  assert.deepEqual(await res.json(), { ok: true, received: 2, new: 2, capped: 0 });

  res = await post(payload(record()), env);
  assert.deepEqual(await res.json(), { ok: true, received: 1, new: 0, capped: 0 });

  const row = env.DB.db.prepare("SELECT COUNT(*) AS n, SUM(docs) AS docs FROM loads").get();
  assert.equal(row.n, 2);
  assert.equal(row.docs, 14);
});

test("a bad record stores nothing, not even the good ones", async () => {
  const env = { DB: fakeD1() };
  const res = await post(payload(record(), record({ title: "x" })), env);
  assert.equal(res.status, 400);
  assert.match((await res.json()).error, /^record 1:/);
  assert.equal(env.DB.db.prepare("SELECT COUNT(*) AS n FROM loads").get().n, 0);
});

test("every bad record is named at once, so a sender drops them all in one retry", async () => {
  const env = { DB: fakeD1() };
  const res = await post(payload(record({ tk: 1 }), record(), record({ title: "x" }), record({ lib_chars: -1 })), env);
  assert.equal(res.status, 400);
  const body = await res.json();
  assert.deepEqual(body.bad, [0, 2, 3]);
  assert.match(body.error, /^record 0: bad tk \(and 2 more\)$/); // older senders read the first index
  assert.equal(env.DB.db.prepare("SELECT COUNT(*) AS n FROM loads").get().n, 0);
});

test("a resend of stored records takes no room under the day limit", async () => {
  const env = { DB: fakeD1() };
  const many = (from, n) => Array.from({ length: n }, (_, i) => record({ seq: from + i, chars: 100 + i, raw: 200 + i }));
  await post(sent(...many(1, MAX_LOADS)), env);
  await post(sent(...many(1 + MAX_LOADS, MAX_LOADS)), env);
  await post(sent(...many(1 + 2 * MAX_LOADS, DAY_LOADS_MAX - 2 * MAX_LOADS - 1)), env); // one place left
  // 150 stored records sent again, then one new one: the new one gets the last place
  const res = await (await post(sent(...many(1, 150), ...many(DAY_LOADS_MAX, 1)), env)).json();
  assert.deepEqual([res.ok, res.new, res.capped], [true, 1, 0]);
  assert.equal(env.DB.db.prepare("SELECT COUNT(*) AS n FROM loads").get().n, DAY_LOADS_MAX);
});

test("characters are bounded by what a real load can be", () => {
  const big = (docs, chars, raw) =>
    record({ docs, fmt: { html: docs, md: 0, pdf: 0, txt: 0 }, chars, raw });
  // a big real load still goes through: one 2.4M-character document, 20M over 7 documents, a
  // page with 1M characters of markup around little text
  assert.equal(recordError(big(1, 2_400_000, 4_000_000), NOW), null);
  assert.equal(recordError(big(7, 20_000_000, 40_000_000), NOW), null);
  assert.equal(recordError(big(1, 1000, 1_010_000), NOW), null);
  for (const [rec, why] of [
    [big(1, 3_000_001, 3_000_001), "more characters than a load has"], // over 3M a document
    [big(7, 20_000_001, 20_000_001), "more characters than a load has"], // over 20M a load
    [big(1, 0, 1_000_001), "raw too far above chars"], // the review's example: raw with nothing loaded
    [big(1, 1000, 1_010_001), "raw too far above chars"],
  ]) {
    assert.equal(recordError(rec, NOW), why, JSON.stringify(rec));
  }
});

test("days: a year of backlog is taken, older or later days are not", () => {
  const day = (ms) => new Date(ms).toISOString().slice(0, 10);
  const now = Date.UTC(2027, 5, 1, 12);
  assert.equal(recordError(record({ day: day(now - 399 * 86_400_000) }), now), null);
  assert.equal(recordError(record({ day: day(now - 401 * 86_400_000) }), now), "bad day");
  assert.equal(recordError(record({ day: day(now + 3 * 86_400_000) }), now), "bad day");
});

test("one request carries at most MAX_IDS install ids; the records of more are named bad", () => {
  const ids = Array.from({ length: MAX_IDS + 2 }, (_, i) => record({ id: `${i}`.padStart(16, "a") }));
  const res = parsePayload(payload(...ids, record({ id: ids[0].id, chars: 1 })), NOW);
  assert.deepEqual(res.bad, [MAX_IDS, MAX_IDS + 1]); // a known id later on is fine
  assert.equal(parsePayload(payload(...ids.slice(0, MAX_IDS)), NOW).error, undefined);
});

test("stats are read once per BADGE_CACHE_SECONDS, not on every GET", async () => {
  const env = { DB: fakeD1() };
  let reads = 0;
  const prepare = env.DB.prepare;
  env.DB.prepare = (sql) => {
    if (sql.startsWith("SELECT COUNT(DISTINCT id)")) reads++;
    return prepare(sql);
  };
  await post(payload(), env);
  for (const p of ["/v1/stats", "/v1/badge/squeezed", "/v1/badge/not-loaded.svg", "/v1/stats"]) {
    assert.equal((await worker.fetch(new Request("https://x.test" + p), env)).status, 200, p);
  }
  assert.equal(reads, 1);
});

test("wrong method, content type, JSON and size", async () => {
  const env = { DB: fakeD1() };
  let res = await worker.fetch(new Request("https://x.test/v1/usage"), env);
  assert.equal(res.status, 405);

  res = await post(payload(), env, { "content-type": "text/plain" });
  assert.equal(res.status, 415);

  res = await post("{not json", env);
  assert.equal(res.status, 400);

  res = await post("x".repeat(300_000), env);
  assert.equal(res.status, 413);
});

test("rate limit answers 429 and stores nothing", async () => {
  const env = { DB: fakeD1(), RATE: { limit: async () => ({ success: false }) } };
  const res = await post(payload(), env);
  assert.equal(res.status, 429);
  assert.equal(env.DB.db.prepare("SELECT COUNT(*) AS n FROM loads").get().n, 0);
});

test("stats are totals only", async () => {
  const env = { DB: fakeD1() };
  await post(payload(record(), record({ id: "0123456789abcdef", chars: 10, raw: 20 })), env);
  const res = await worker.fetch(new Request("https://x.test/v1/stats"), env);
  assert.equal(res.status, 200);
  assert.deepEqual(await res.json(), {
    installs: 2,
    loads: 2,
    documents: 14,
    raw_chars: 69655 + 20,
    chars: 69652 + 10,
    // per record with its own tk (2400): (3 + 10) chars squeezed, (lib_chars - chars) not loaded
    tokens_squeezed: Math.round((3 * 1000) / 2400 + (10 * 1000) / 2400),
    tokens_from_squeeze: Math.round((3 * 1000) / 2400 + (10 * 1000) / 2400),
    tokens_from_conversion: 0, // version 1 records do not say which formats their characters are
    chat_loads: 0,
    loads_with_formats: 0,
    tokens_not_loaded: Math.round(((2239282 - 69652) * 1000) / 2400 + ((2239282 - 10) * 1000) / 2400),
  });
});

test("one install adds at most DAY_LOADS_MAX loads a day; the rest are dropped, not refused", async () => {
  const env = { DB: fakeD1() };
  const many = (from, n) => Array.from({ length: n }, (_, i) => record({ seq: from + i, chars: 100 + i, raw: 200 + i }));
  const first = await (await post(sent(...many(1, MAX_LOADS)), env)).json();
  assert.deepEqual([first.ok, first.new, first.capped], [true, MAX_LOADS, 0]);
  await post(sent(...many(1 + MAX_LOADS, MAX_LOADS)), env);
  const third = await (await post(sent(...many(1 + 2 * MAX_LOADS, MAX_LOADS)), env)).json();
  assert.equal(third.ok, true);
  assert.equal(third.new, DAY_LOADS_MAX - 2 * MAX_LOADS); // 100 of the 200 fit
  const n = env.DB.db.prepare("SELECT COUNT(*) AS n FROM loads").get().n;
  assert.equal(n, DAY_LOADS_MAX);
  assert.equal(third.capped, MAX_LOADS - (DAY_LOADS_MAX - 2 * MAX_LOADS));
  // another install, or another day, has its own allowance
  const other = await (await post(sent(record({ id: "0123456789abcdef" }), record({ day: "2026-11-15" })), env)).json();
  assert.deepEqual([other.new, other.capped], [2, 0]);
});

test("badges: shields.io endpoint JSON with the two token totals", async () => {
  const env = { DB: fakeD1() };
  await post(sent(record({ raw: 69652 + 2400, lib_chars: 69652 }), record({ lib_chars: 69652 + 2_400_000 })), env);
  let res = await worker.fetch(new Request("https://x.test/v1/badge/squeezed"), env);
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("cache-control"), "public, max-age=300"); // shields.io's minimum
  assert.deepEqual(await res.json(), {
    schemaVersion: 1, label: "est. tokens squeezed", message: "1.00k", color: "brightgreen", cacheSeconds: 300,
  });
  res = await worker.fetch(new Request("https://x.test/v1/badge/not-loaded"), env);
  assert.equal((await res.json()).message, "1.00M");
  for (const p of ["/v1/badge/", "/v1/badge/toString", "/v1/badge/__proto__", "/v1/badge/squeezed/x"]) {
    assert.equal((await worker.fetch(new Request("https://x.test" + p), env)).status, 404, p);
  }
  res = await worker.fetch(new Request("https://x.test/v1/badge/squeezed", { method: "POST" }), env);
  assert.equal(res.status, 405);
});

test("badges: SVG images drawn by the Worker itself", async () => {
  const env = { DB: fakeD1() };
  await post(sent(record({ raw: 69652 + 2400, lib_chars: 69652 }), record({ lib_chars: 69652 + 2_400_000 })), env);
  let res = await worker.fetch(new Request("https://x.test/v1/badge/squeezed.svg"), env);
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "image/svg+xml; charset=utf-8");
  assert.equal(res.headers.get("cache-control"), "public, max-age=300");
  let svg = await res.text();
  assert.match(svg, /^<svg xmlns="http:\/\/www.w3.org\/2000\/svg" width="\d+" height="20"/);
  assert.match(svg, /<title>est. tokens squeezed: 1.00k<\/title>/);
  assert.match(svg, /fill="#4c1"/);
  svg = await (await worker.fetch(new Request("https://x.test/v1/badge/not-loaded.svg"), env)).text();
  assert.match(svg, /<title>est. tokens not loaded: 1.00M<\/title>/);
  for (const p of ["/v1/badge/.svg", "/v1/badge/toString.svg", "/v1/badge/squeezed.svg/x", "/v1/badge/squeezed.png"]) {
    assert.equal((await worker.fetch(new Request("https://x.test" + p), env)).status, 404, p);
  }
  res = await worker.fetch(new Request("https://x.test/v1/badge/squeezed.svg", { method: "POST" }), env);
  assert.equal(res.status, 405);
  assert.match(badgeSvg("a<b", "&", "#fff"), /<title>a&lt;b: &amp;<\/title>/);
});

test("short numbers for badges", () => {
  assert.deepEqual([0, 999, 1000, 1234, 99_960, 123_456, 1_061_213, 2_712_345, 72_342_900, 3e9].map(short),
    ["0", "999", "1.00k", "1.23k", "99.96k", "123.46k", "1.06M", "2.71M", "72.34M", "3.00B"]);
});

test("nothing else is served", async () => {
  const env = { DB: fakeD1() };
  assert.equal((await worker.fetch(new Request("https://x.test/"), env)).status, 200);
  assert.equal((await worker.fetch(new Request("https://x.test/admin"), env)).status, 404);
});

test("version 2 records: chats, characters per format, and they must add up", () => {
  assert.equal(recordError(record2(), NOW), null);
  assert.equal(recordError(record2({ fmt: { chat: 7, html: 0, md: 0, pdf: 0, txt: 0 }, fmt_chars: { chat: 69652, html: 0, md: 0, pdf: 0, txt: 0 } }), NOW), null);
  const bad = [
    record2({ fmt_chars: undefined }), // v2 needs fmt_chars
    record2({ fmt_chars: { chat: 0, html: 1, md: 1, pdf: 0, txt: 0 } }), // does not add up to chars
    record2({ fmt_chars: { html: 40000, md: 29652, pdf: 0, txt: 0 } }), // chat missing
    record2({ fmt: { html: 4, md: 3, pdf: 0, txt: 0 } }), // v1 fmt in a v2 record
    record2({ fmt: { chat: 1, html: 4, md: 3, pdf: 0, txt: 0 } }), // does not add up to docs
    record2({ fmt_chars: { chat: 0, html: -1, md: 69653, pdf: 0, txt: 0 } }),
    record({ fmt_chars: { chat: 0, html: 40000, md: 29652, pdf: 0, txt: 0 } }), // v1 has none
    record2({ v: 3 }),
    record2({ title: "x" }),
  ];
  for (const rec of bad) assert.notEqual(recordError(rec, NOW), null, JSON.stringify(rec));
  const { rows } = parsePayload(sent(record2()), NOW);
  assert.deepEqual([rows[0].chat, rows[0].html_chars, rows[0].md_chars, rows[0].pdf_chars], [0, 40000, 29652, 0]);
  assert.equal(parsePayload(payload(record2()), NOW).error, undefined); // schema 1 file, v2 record
});

test("characters are tied to the documents of their format", () => {
  const none = { chat: 0, html: 0, md: 0, pdf: 0, txt: 0 };
  const cases = [
    // PDF characters (1.2 tokens saved each) from a load with no PDF in it
    [record2({ fmt_chars: { ...none, md: 29652, pdf: 40000 } }), "fmt_chars pdf without pdf documents"],
    [record2({ fmt: { ...none, html: 7 } }), "fmt_chars md without md documents"],
    // nothing loaded, yet characters squeezed and loaded
    [record({ docs: 0, fmt: { html: 0, md: 0, pdf: 0, txt: 0 } }), "characters without documents"],
    [record2({ docs: 0, fmt: none, fmt_chars: none, chars: 0 }), "characters without documents"],
    // Markdown is never what a load is counted against unless it was loaded as Markdown
    [record3({ vs_chars: { ...none, md: 69652 } }), "vs_chars md more than fmt_chars md"],
  ];
  for (const [rec, why] of cases) assert.equal(recordError(rec, NOW), why, JSON.stringify(rec));
  // what the app writes still goes through: a blank document (0 characters) and a twin counted as PDF
  assert.equal(recordError(record2({ fmt: { ...none, html: 4, md: 3, txt: 1 }, docs: 8 }), NOW), null);
  assert.equal(recordError(record3(), NOW), null);
});

test("version 1 hashes are unchanged; version 2 adds its numbers to the hash", async () => {
  const old = createHash("sha256")
    .update("7d75b3c23f2e4970|2026-11-16|7|0|4|3|0|113432|69655|69652|114|2239282|2400")
    .digest("hex");
  assert.equal(await rowHash(parsePayload(payload(), NOW).rows[0]), old);
  const a = await rowHash(parsePayload(payload(record2()), NOW).rows[0]);
  const b = await rowHash(parsePayload(payload(record2({ fmt_chars: { chat: 0, html: 39999, md: 29653, pdf: 0, txt: 0 } })), NOW).rows[0]);
  assert.notEqual(a, old);
  assert.notEqual(a, b);
});

test("tokens squeezed = the squeeze + reading text instead of the HTML/PDF original", async () => {
  const env = { DB: fakeD1() };
  // 2400 characters per 1000 tokens. One load: 4800 raw -> 2400 loaded (squeeze 2400 chars),
  // 1000 html chars (saves 0.73 each) and 500 pdf chars (saves 1.2 each) and 900 md, no saving.
  const rec = record2({
    raw: 4800, chars: 2400, tk: 2400,
    docs: 6, fmt: { chat: 0, html: 2, md: 2, pdf: 2, txt: 0 },
    fmt_chars: { chat: 0, html: 1000, md: 900, pdf: 500, txt: 0 },
  });
  await post(sent(rec, record()), env); // plus one version 1 load: 3 chars squeezed, no conversion part
  const stats = await (await worker.fetch(new Request("https://x.test/v1/stats"), env)).json();
  const squeeze = (2400 * 1000) / 2400 + (3 * 1000) / 2400;
  const convert = ((1000 * 0.73 + 500 * 1.2) * 1000) / 2400;
  assert.equal(stats.tokens_from_squeeze, Math.round(squeeze));
  assert.equal(stats.tokens_from_conversion, Math.round(convert));
  assert.equal(stats.tokens_squeezed, Math.round(squeeze + convert));
  assert.equal(stats.loads_with_formats, 1);
  const badge = await (await worker.fetch(new Request("https://x.test/v1/badge/squeezed"), env)).json();
  assert.equal(badge.message, short(squeeze + convert));
});

test("version 3: the conversion saving is counted against the format read before", async () => {
  const env = { DB: fakeD1() };
  // loaded: 40000 HTML chars + 29652 md; the user read PDFs before and all 4 HTML reports exist as PDF
  await post(sent(record3(), record2({ seq: 2 })), env); // plus a version 2 load: counted as loaded (HTML)
  const stats = await (await worker.fetch(new Request("https://x.test/v1/stats"), env)).json();
  assert.equal(stats.tokens_from_conversion, Math.round(((40000 * 1.2) * 1000) / 2400 + ((40000 * 0.73) * 1000) / 2400));
  assert.equal(stats.loads, 2);
});

test("version 3 records are checked", () => {
  assert.equal(recordError(record3(), NOW), null);
  for (const bad of [
    record3({ vs_chars: undefined }), // v3 needs vs_chars
    record3({ vs_chars: { chat: 0, html: 0, md: 29652, pdf: 40001, txt: 0 } }), // does not add up to chars
    record3({ vs_chars: { html: 0, md: 29652, pdf: 40000, txt: 0 } }), // chat missing
    record3({ vs_chars: { chat: 0, html: -1, md: 29653, pdf: 40000, txt: 0 } }),
    record3({ vs_chars: { chat: 1, html: 0, md: 29651, pdf: 40000, txt: 0 } }), // a chat counted as something else
    record2({ vs_chars: { chat: 0, html: 0, md: 29652, pdf: 40000, txt: 0 } }), // v2 has none
  ]) {
    assert.notEqual(recordError(bad, NOW), null, JSON.stringify(bad.vs_chars));
  }
});

test("chat loads are counted as loads and have no conversion saving", async () => {
  const env = { DB: fakeD1() };
  const chat = record2({
    docs: 2, fmt: { chat: 2, html: 0, md: 0, pdf: 0, txt: 0 },
    fmt_chars: { chat: 69652, html: 0, md: 0, pdf: 0, txt: 0 }, raw: 69652,
  });
  await post(sent(chat), env);
  const stats = await (await worker.fetch(new Request("https://x.test/v1/stats"), env)).json();
  assert.equal(stats.chat_loads, 1);
  assert.equal(stats.tokens_from_conversion, 0);
  assert.equal(stats.tokens_from_squeeze, 0);
  assert.equal(stats.documents, 2);
});

test("the migration brings an old table to the new shape", () => {
  const db = new DatabaseSync(":memory:");
  // the table as it was before record version 2
  db.exec(`CREATE TABLE loads (h TEXT PRIMARY KEY, id TEXT NOT NULL, day TEXT NOT NULL, docs INTEGER NOT NULL,
    pdf INTEGER NOT NULL, html INTEGER NOT NULL, md INTEGER NOT NULL, txt INTEGER NOT NULL, src_bytes INTEGER NOT NULL,
    raw INTEGER NOT NULL, chars INTEGER NOT NULL, lib_docs INTEGER NOT NULL, lib_chars INTEGER NOT NULL, tk INTEGER NOT NULL)`);
  db.exec("INSERT INTO loads VALUES ('h','7d75b3c23f2e4970','2026-11-16',1,0,1,0,0,1,1,1,1,1,2400)");
  db.exec(readFileSync(new URL("../migrations/0002_formats.sql", import.meta.url), "utf8"));
  db.exec(readFileSync(new URL("../migrations/0003_vs.sql", import.meta.url), "utf8"));
  const row = db.prepare("SELECT chat, pdf_chars, html_chars, chat_chars, vs_pdf_chars, vs_html_chars FROM loads").get();
  assert.deepEqual({ ...row }, {
    chat: 0, pdf_chars: null, html_chars: null, chat_chars: null, vs_pdf_chars: null, vs_html_chars: null,
  });
  // the migrated table has the same columns as a fresh one
  const fresh = new DatabaseSync(":memory:");
  fresh.exec(readFileSync(new URL("../schema.sql", import.meta.url), "utf8"));
  const cols = (d) => d.prepare("PRAGMA table_info(loads)").all().map((c) => c.name).sort();
  assert.deepEqual(cols(db), cols(fresh));
});

test("badge numbers that round up move to the next unit", () => {
  assert.equal(short(999), "999");
  assert.equal(short(999_994), "999.99k");
  assert.equal(short(999_995), "1.00M");
  assert.equal(short(999_995_000), "1.00B");
  assert.equal(short(2_712_345), "2.71M");
});

test("wrangler.toml binds the rate limiter the Worker asks for", async () => {
  const { readFile } = await import("node:fs/promises");
  const toml = await readFile(new URL("../wrangler.toml", import.meta.url), "utf8");
  const block = toml.split("\n").filter((l) => !l.trimStart().startsWith("#")).join("\n");
  assert.match(block, /\[\[ratelimits\]\]\s*\nname = "RATE"/);
  assert.match(block, /period = (10|60)\n/);
});
