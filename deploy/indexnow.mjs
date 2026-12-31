#!/usr/bin/env node
// Tells search engines that take IndexNow (Bing, Yandex, Seznam, Naver; not
// Google) about every page in the live site's sitemap, so new blog posts are
// crawled within hours instead of days. See deploy/SEO.md.
//
//   TABDOOR_SITE_URL=https://tabdoor.example.com TABDOOR_INDEXNOW_KEY=<key> node deploy/indexnow.mjs
//
// The web image must have been built with the same TABDOOR_INDEXNOW_KEY, so the
// site serves /<key>.txt: that file is how the engines know the ping is ours.
// Safe to run after every deploy: engines ignore pages that haven't changed.

const site = (process.env.TABDOOR_SITE_URL ?? '').replace(/\/+$/, '');
const key = (process.env.TABDOOR_INDEXNOW_KEY ?? '').trim();
if (!/^https:\/\/[^/]+$/.test(site)) fail('TABDOOR_SITE_URL: the public address, like https://tabdoor.example.com');
if (!/^[A-Za-z0-9-]{8,128}$/.test(key)) fail('TABDOOR_INDEXNOW_KEY: 8 to 128 letters, digits or dashes');

const keyLocation = `${site}/${key}.txt`;
const served = await get(keyLocation);
if (served.trim() !== key) fail(`${keyLocation} doesn't serve the key: deploy a web image built with TABDOOR_INDEXNOW_KEY first`);

const sitemap = await get(`${site}/sitemap.xml`);
const urls = [...sitemap.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1].trim()).filter((u) => u.startsWith(`${site}/`) || u === site);
if (!urls.length) fail(`${site}/sitemap.xml lists no pages: was the web image built with TABDOOR_SITE_URL?`);

const res = await request('https://api.indexnow.org/indexnow', {
  method: 'POST',
  headers: { 'content-type': 'application/json; charset=utf-8' },
  body: JSON.stringify({ host: new URL(site).host, key, keyLocation, urlList: urls }),
});
// 200: accepted; 202: accepted, key check pending. Anything else is an error.
if (res.status !== 200 && res.status !== 202) fail(`IndexNow answered ${res.status}: ${(await res.text()).slice(0, 300)}`);
console.log(`IndexNow: sent ${urls.length} pages (${res.status})`);

async function get(url) {
  const res = await request(url);
  if (!res.ok) fail(`${url}: HTTP ${res.status}`);
  return res.text();
}

/** fetch, tried again when there's no answer or a 5xx: this runs right after a deploy, while the site may still be switching over. */
async function request(url, init) {
  for (let left = 5; ; left--) {
    let why;
    try {
      const res = await fetch(url, { ...init, signal: AbortSignal.timeout(15_000) });
      if (res.status < 500 || !left) return res;
      why = `HTTP ${res.status}`;
    } catch (e) {
      why = e.cause?.message || e.message;
      if (!left) fail(`${url}: ${why}`);
    }
    console.error(`${url}: ${why}, trying again in 5 s`);
    await new Promise((done) => setTimeout(done, 5000));
  }
}

function fail(msg) {
  console.error(msg);
  process.exit(1);
}
