/**
 * Try it's suggested sentence, per spoken language. Sample speech, not UI
 * copy, so not in i18n. Each has a filler and a self-correction, in square
 * brackets: what the cleanup takes out. Each is a sample of
 * `bench/cleanup/samples.json` too (`*-practice-phrase`), where both cleanup
 * models must leave it as the screen then says: change the two together.
 */
const PRACTICE: Record<string, string> = {
  en: "[Um,] let's meet on Tuesday [at five, no, sorry,] at six.",
  es: "[Eh,] quedamos el martes [a las cinco, no, perdona,] a las seis.",
  fr: "[Euh,] on se voit mardi [à cinq heures, non, pardon,] à six heures.",
  de: "[Ähm,] wir treffen uns am Dienstag [um fünf, nein, Entschuldigung,] um sechs.",
  it: "[Ehm,] ci vediamo martedì [alle cinque, no, scusa,] alle sei.",
  pt: "[Hum,] combinamos na terça [às cinco, não, desculpa,] às seis.",
};

export interface PracticePart {
  text: string;
  /** The cleanup drops it. */
  dropped: boolean;
}

/** The sentence for the first spoken language that has one; none otherwise,
 *  and Try it then asks for any sentence. */
export const practiceLine = (
  languages: string[],
): { language: string; parts: PracticePart[] } | null => {
  const language = languages.find((code) => PRACTICE[code]);
  if (!language) return null;
  const parts = PRACTICE[language]
    .split(/(\[[^\]]*\])/)
    .filter(Boolean)
    .map((piece) =>
      piece.startsWith("[")
        ? { text: piece.slice(1, -1), dropped: true }
        : { text: piece, dropped: false },
    );
  return { language, parts };
};
