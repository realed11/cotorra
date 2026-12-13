// Run with `bun test`.
import assert from "node:assert/strict";
import { test } from "node:test";
import type { Lang } from "./copy";
import { pick } from "./negotiate";

const expect = (lang: Lang) => ({
  toBe: (wanted: Lang) => assert.equal(lang, wanted),
});

test("the browser's first language of ours wins", () => {
  expect(pick("es-ES,es;q=0.9,en;q=0.8")).toBe("es");
  expect(pick("fr-CA,fr;q=0.9,en-CA;q=0.8,en;q=0.7")).toBe("fr");
  expect(pick("zh-CN,zh;q=0.9")).toBe("zh");
  expect(pick("zh-TW,zh;q=0.9,en;q=0.8")).toBe("zh");
  expect(pick("hi-IN,hi;q=0.9,en;q=0.8")).toBe("hi");
  expect(pick("ar-EG")).toBe("ar");
  expect(pick("pt-BR,pt;q=0.9,en;q=0.8")).toBe("pt");
  expect(pick("pt-PT")).toBe("pt");
  expect(pick("en-US,en;q=0.9,es;q=0.8")).toBe("en");
});

test("a language without a page falls to the next one", () => {
  expect(pick("de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7")).toBe("en");
  expect(pick("de-DE,de;q=0.9,fr;q=0.8,en;q=0.7")).toBe("fr");
  expect(pick("it-IT,it;q=0.9,es;q=0.8")).toBe("es");
});

test("weights order the list, whatever the order it is written in", () => {
  expect(pick("en;q=0.5,es;q=0.9")).toBe("es");
  expect(pick("es;q=0,fr;q=0.2")).toBe("fr");
  expect(pick("ES-mx")).toBe("es");
});

test("a language close to one of ours takes it", () => {
  expect(pick("ca-ES,ca;q=0.9")).toBe("es");
  expect(pick("gl")).toBe("es");
  expect(pick("yue-HK")).toBe("zh");
  expect(pick("bho-IN")).toBe("hi");
});

test("an English reader gets English wherever they are", () => {
  expect(pick("en-IN,en;q=0.9", "IN")).toBe("en");
  expect(pick("en-GB", "ES")).toBe("en");
});

test("the country decides only when no language is ours", () => {
  expect(pick("de-DE,de;q=0.9", "ES")).toBe("es");
  expect(pick("de-DE,de;q=0.9", "DE")).toBe("en");
  expect(pick("de", "mx")).toBe("es");
  expect(pick("ja-JP,ja;q=0.9", "BR")).toBe("pt");
  expect(pick("ta-IN", "IN")).toBe("en");
  expect(pick("bn-BD", "BD")).toBe("en");
  expect(pick("ko", "CN")).toBe("zh");
});

test("a request that names no language is not a reader: English", () => {
  expect(pick(null, "FR")).toBe("en");
  expect(pick("", "CN")).toBe("en");
  expect(pick("*", "BR")).toBe("en");
});

test("nothing to go by is English", () => {
  expect(pick(null)).toBe("en");
  expect(pick("")).toBe("en");
  expect(pick(";;,,", null)).toBe("en");
  expect(pick("tlh")).toBe("en");
});
