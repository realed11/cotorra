// The shape of a language's copy, and where each language lives.
//
// A page shows an example only where the app does that in the page's language:
// a language file leaves out the scenes its language does not have
// (`personal`, `format` and the cards inside them are optional). Every example
// sentence was run through the app's own text path before it was written here;
// keep it that way when one changes (see site/README.md).

export const langs = ["en", "es", "fr", "pt", "zh", "hi", "ar"] as const;
export type Lang = (typeof langs)[number];

export const home = (lang: Lang) => (lang === "en" ? "/" : `/${lang}/`);
export const privacy = (lang: Lang) =>
  lang === "en"
    ? "/privacy/"
    : lang === "es"
      ? "/es/privacidad/"
      : `/${lang}/privacy/`;

/** A title and one line under it. */
export interface Card {
  title: string;
  text: string;
}

/** A card where a rule turns one text into another inside a sentence. */
export interface Swap extends Card {
  from: string;
  to: string;
  /** The sentence around the text that changes. */
  before: string;
  after: string;
}

export interface Tone {
  category: string;
  tone: string;
  text: string;
}

/** What is said, how long it takes, and whether it is a command. */
export type Phrase = [text: string, ms: number, command?: boolean];

export type Page =
  | { kind: "list"; intro: string; items: string[] }
  | { kind: "paragraphs"; first: string; second: string }
  | { kind: "shortcut"; before: string; expansion: string; after: string };

export interface FormatPart extends Card {
  said: Phrase[];
  /** How long the result stays on screen, in milliseconds. */
  hold: number;
  page: Page;
}

/** A model and what it is for. */
export type Model = [name: string, trait: string];

export interface Copy {
  /** Set for a language written right to left. */
  dir?: "rtl";
  title: string;
  description: string;
  skip: string;
  nav: {
    label: string;
    personal: string;
    how: string;
    install: string;
    faq: string;
    privacy: string;
    home: string;
  };
  hero: {
    /** The title's two sentences; each stays on one line where it fits. */
    title: [string, string];
    lead: [string, string];
  };
  actions: {
    download: string;
    github: string;
  };
  demo: {
    /** For screen readers; `{spoken}` and `{written}` are filled in. */
    caption: string;
    /** The words before and after the key in "Hold fn and speak". */
    hint: [string, string];
    spoken: string;
    written: string;
  };
  scene: {
    pause: string;
    play: string;
  };
  personal?: {
    title: string;
    learn?: Card & {
      before: string;
      wrong: string;
      right: string;
      after: string;
      notice: string;
    };
    fix?: Swap;
    screen?: Card & {
      name: string;
      surname: string;
      before: string;
      after: string;
    };
    tone?: Card & {
      legend: string;
      samples: [Tone, Tone, Tone];
    };
  };
  format?: {
    title: string;
    legend: string;
    parts: FormatPart[];
  };
  local: {
    title: string;
    text: string;
    facts: [string, string, string, string];
    more: string;
    shotAlt: string;
    shotCaption: string;
  };
  models: {
    title: string;
    text: string;
    voice: string;
    result: string;
    speech: { title: string; models: [Model, Model] };
    /** Left out where the cleanup does not run on the language. */
    cleanup?: { title: string; models: [Model, Model] };
  };
  install: {
    title: string;
    text: string;
    brew: Card & { copy: string; copied: string };
    download: Card;
    source: Card & { link: string };
    /** What the first launch asks for. */
    first: string;
  };
  faq: {
    title: string;
    /** HTML; `{handy}` and `{license}` are links. */
    credit: string;
    /** `a` is HTML; `{privacy}` is a link. */
    items: { q: string; a: string }[];
  };
  closing: {
    line: string;
    /** HTML shown until there is an installer; `{build}` is a link. */
    soon: string;
  };
  footer: {
    by: string;
    license: string;
  };
  privacy: {
    title: string;
    description: string;
    heading: string;
    lede: string;
    /** `p` and each `ul` item are HTML; `{analytics}` is a link. */
    sections: { h: string; blocks: ({ p: string } | { ul: string[] })[] }[];
  };
}
