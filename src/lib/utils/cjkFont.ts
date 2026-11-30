/**
 * The UI font for Handy's own CJK strings (language names, Demo's lines),
 * whatever font their container uses.
 */
const CJK =
  /[\p{Script=Han}\p{Script=Hangul}\p{Script=Hiragana}\p{Script=Katakana}]/u;

export const cjkSubsetFont = (text: string) =>
  CJK.test(text) ? "font-cjk-subset" : undefined;
