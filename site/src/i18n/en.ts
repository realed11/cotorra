import type { Copy } from "./copy";

const en: Copy = {
  title: "Cotorra · Open-source, offline voice dictation for Mac",
  description:
    "An open-source alternative to Wispr Flow and Willow for Mac. Choose your vocabulary, writing style and local speech models.",
  skip: "Skip to content",
  nav: {
    label: "Main",
    personal: "Make it yours",
    how: "How it works",
    install: "Install",
    faq: "FAQ",
    privacy: "Privacy",
    home: "Home",
  },
  hero: {
    title: ["You speak.", "Cotorra writes."],
    lead: [
      "An open-source alternative to Wispr Flow and Willow.",
      "Free, no account, works offline.",
    ],
  },
  actions: {
    download: "Download for Mac",
    github: "View on GitHub",
  },
  demo: {
    caption: "Dictation example. You say “{spoken}” Cotorra writes “{written}”",
    hint: ["Hold", "and speak"],
    spoken: "Um, let’s meet on Tuesday, no, sorry, Wednesday at ten thirty.",
    written: "Let’s meet on Wednesday at 10:30.",
  },
  scene: {
    pause: "Pause animation",
    play: "Play animation",
  },
  personal: {
    title: "Your words. Your writing style.",
    learn: {
      title: "Learns your words",
      text: "Add your names and terms. Fix one after dictating and Cotorra learns it.",
      before: "Message",
      wrong: "Shivon",
      right: "Siobhan",
      after: "",
      notice: "Added to your vocabulary:",
    },
    fix: {
      title: "Fix it once",
      text: "Save a correction and it applies to every dictation.",
      from: "Brisa Lab",
      to: "BrisaLab",
      before: "We launch",
      after: "today",
    },
    screen: {
      title: "Reads the names on screen",
      text: "Catherine or Katherine? It spells a name the way your app shows it, with no screenshots.",
      name: "Katherine",
      surname: "Ross",
      before: "Thanks,",
      after: "",
    },
    tone: {
      title: "One dictation, three tones.",
      text: "Capitals and the final full stop to suit each app. Your words stay the same.",
      legend: "Switch apps to compare",
      samples: [
        {
          category: "Email",
          tone: "As dictated",
          text: "Thanks, Marta. See you tomorrow.",
        },
        {
          category: "Work chat",
          tone: "Casual",
          text: "Thanks, Marta. See you tomorrow",
        },
        {
          category: "Personal chat",
          tone: "Very casual",
          text: "thanks, marta. see you tomorrow",
        },
      ],
    },
  },
  format: {
    title: "Format with your voice.",
    legend: "Examples",
    parts: [
      {
        title: "Lists",
        text: "Say “first”, “second” and “third”.",
        said: [
          ["Three things for tomorrow", 1300],
          ["first, review the contract", 1150],
          ["second, call the accountant", 1150],
          ["and third, send the invoice", 1250],
        ],
        hold: 3800,
        page: {
          kind: "list",
          intro: "Three things for tomorrow:",
          items: [
            "Review the contract",
            "Call the accountant",
            "Send the invoice",
          ],
        },
      },
      {
        title: "Paragraphs",
        text: "Say “new paragraph” and keep talking.",
        said: [
          ["The budget is approved", 1300],
          ["“new paragraph”", 1150, true],
          ["we start on Monday", 1150],
        ],
        hold: 3600,
        page: {
          kind: "paragraphs",
          first: "The budget is approved.",
          second: "We start on Monday.",
        },
      },
      {
        title: "Text shortcuts",
        text: "Say “my office” and it types the whole address.",
        said: [
          ["Let’s meet at", 1100],
          ["“my office”", 1250, true],
        ],
        hold: 3800,
        page: {
          kind: "shortcut",
          before: "Let’s meet at",
          expansion: "12 Market Street, Suite 3",
          after: ".",
        },
      },
    ],
  },
  local: {
    title: "Your voice stays on your Mac.",
    text: "Your Mac handles speech recognition and cleanup. The audio never leaves it.",
    facts: ["Works offline", "No account", "No subscription", "No word limit"],
    more: "How Cotorra handles your data",
    shotAlt: "Enlarge Cotorra’s Summary screen with recent dictations",
    shotCaption: "Cotorra’s Summary screen with sample data",
  },
  models: {
    title: "Choose your own models",
    text: "Cotorra suggests a pair for your languages and your Mac. Change either one in Settings.",
    voice: "Your voice",
    result: "Your text",
    speech: {
      title: "Recognises your voice",
      models: [
        ["Parakeet Ultra", "English, Spanish and 23 more European languages"],
        ["Whisper", "Covers 100 languages"],
      ],
    },
    cleanup: {
      title: "Shapes the text",
      models: [
        ["Gemma 4 E2B", "Uses your vocabulary and formats lists"],
        ["Spokenly Cleanup 1", "Lighter and faster"],
      ],
    },
  },
  install: {
    title: "Install Cotorra",
    text: "Free, for Apple Silicon Macs with macOS 14 or later.",
    brew: {
      title: "Homebrew",
      text: "Paste this line in Terminal.",
      copy: "Copy",
      copied: "Copied",
    },
    download: {
      title: "Disk image",
      text: "Open it and drag Cotorra to Applications.",
    },
    source: {
      title: "From source",
      text: "Read the code and build it yourself.",
      link: "Build guide",
    },
    first:
      "On first launch Cotorra asks for the microphone and Accessibility permissions and downloads its models, about 1.4 GB.",
  },
  faq: {
    title: "Before you start",
    credit:
      'Cotorra is an independent project built on <a href="{handy}">Handy</a> by CJ Pais. Read, change and share the code under the <a href="{license}">MIT license</a>.',
    items: [
      {
        q: "Which Macs are supported?",
        a: "Apple Silicon (M1 or later), with macOS 14 or later.",
      },
      {
        q: "How much space do the models need?",
        a: "About 1.4 GB for the usual models on a Mac with less than 16 GB of memory, and about 3.9 GB from 16 GB, where the default cleanup model is larger. Setup may pick another speech model for your languages.",
      },
      {
        q: "Which permissions does Cotorra need?",
        a: "Microphone, to hear you. Accessibility, to type the text and read the names near your cursor.",
      },
      {
        q: "How does Cotorra use app context?",
        a: 'If enabled, Cotorra uses Accessibility to read the window title, the text near your cursor and your selection. It also looks for names on the clipboard. This happens on your Mac without taking screenshots. You can exclude apps or turn context off in Settings. <a href="{privacy}">More about privacy</a>',
      },
      {
        q: "What languages can I dictate in?",
        a: "Parakeet Ultra, the usual speech model, understands 25 European languages, and setup picks a model for the languages you choose. Cotorra is built and tested in Spanish and English.",
      },
      {
        q: "When does Cotorra go online?",
        a: "To download models and check GitHub for updates. You can turn off update checks in Settings. If you connect an external AI service, it receives the text when you use its shortcut. Audio stays on your Mac.",
      },
      {
        q: "How do I dictate hands-free?",
        a: "Double-tap Fn to start and press it again to finish. Press Esc to cancel. You can recover cancelled recordings that contain speech from your history.",
      },
      {
        q: "Can I transcribe a file?",
        a: "Yes. Drop an audio or video file onto the Cotorra window. You’ll find the transcript in Dictations.",
      },
    ],
  },
  closing: {
    line: "Free and open source, for Apple Silicon Macs.",
  },
  footer: {
    by: "Made by",
    license: "MIT license",
  },
  privacy: {
    title: "Privacy · Cotorra",
    description:
      "What Cotorra keeps on your Mac, the only times it goes online, and what this website records.",
    heading: "Privacy",
    lede: "Cotorra has no account, no analytics and no server of its own. Your audio never leaves your Mac. Your text leaves it only if you set up one of the two optional features described below.",
    sections: [
      {
        h: "What stays on your Mac",
        blocks: [
          {
            ul: [
              "<strong>Your audio and your text.</strong> Speech recognition and cleanup run on your Mac. The history of your dictations and their recordings is stored in <code>~/Library/Application Support/dev.cotorra.app</code>. By default, Cotorra keeps the last 200 dictations. You can change the limit or choose a time period in Settings. If you cancel while recording, Cotorra can keep the audio for recovery when it has at least a second of speech. Saved dictations and file transcriptions stay until you delete them.",
              "<strong>Daily word counts and speaking time</strong> remain after you delete dictations. These totals contain neither text nor audio.",
              "<strong>Your vocabulary, shortcuts and settings</strong> live in the same folder. Cotorra does not encrypt your settings, your history or your recordings. Keep this folder private when asking for help.",
              "<strong>Provider keys</strong> you add are kept in the macOS Keychain, encrypted by the system. Up to version 0.1.8 they were in <code>settings_store.json</code>; later versions move them to the Keychain when they open and take them out of that file. One the Keychain refuses stays in that file and is tried again the next time.",
              "<strong>The app’s log</strong>, in <code>~/Library/Logs/dev.cotorra.app</code>. Nothing sends it anywhere. If you report a problem, you choose what to copy.",
            ],
          },
        ],
      },
      {
        h: "What Cotorra reads while you dictate",
        blocks: [
          {
            p: "With the Accessibility permission, Cotorra looks at which app you are dictating into, the text around the cursor and the names there and on the clipboard. It uses them, on your Mac, to fit the spacing and to spell names the way they are already written.",
          },
          {
            ul: [
              "In a field that macOS marks as a password field, this reading skips the field and the clipboard. It still sees which app is in front and the title of its window.",
              "In the password managers it knows, such as 1Password, Bitwarden, KeePassXC, Apple’s Passwords and Keychain Access, and in any app you add to the list in Settings, this reading takes nothing but which app it is.",
              "You can turn this reading off in Settings.",
              "If you fix a word right after dictating, Cotorra can add it to your vocabulary. That is a setting too, and it stays on your Mac.",
            ],
          },
          {
            p: "Pasting is separate from that reading, and those settings and lists do not change it. By default Cotorra types your text by pasting it: it reads the text or image on the clipboard to keep it, puts your dictation there, pastes it into the app in front, and then tries to put back what you had. If Cotorra detects that there is nothing to paste into, it leaves your dictation on the clipboard. All of it happens on your Mac.",
          },
        ],
      },
      {
        h: "When Cotorra goes online",
        blocks: [
          {
            ul: [
              "<strong>To download models.</strong> The speech and cleanup models, and a small language detector, come from Hugging Face by default; a few older speech models come from Handy’s file server. Those servers see a download from your IP address, as any website does, and nothing about what you dictate.",
              "<strong>To check for updates.</strong> While update checks are on, the app asks GitHub whether a newer version exists: at startup, when you turn the checks on and when you ask. If you accept an update, it checks once more and downloads it from there. You can turn the checks off in Settings.",
            ],
          },
        ],
      },
      {
        h: "Two optional features that send text",
        blocks: [
          { p: "Both are off until you set them up yourself." },
          {
            ul: [
              "<strong>Post-processing with a provider.</strong> You can add a provider such as OpenAI or Anthropic, with your own key if it needs one, and a prompt. When you dictate with the post-processing shortcut, the text of that dictation and your prompt go to that provider, under its terms. Cotorra can also ask the provider for its list of models when you pick it in Settings or refresh the list. Your audio is not sent.",
              "<strong>A hook of your own.</strong> If you put a program at <code>~/Library/Application Support/dev.cotorra.app/hooks/transcription</code>, Cotorra hands it, on your Mac, the text of each dictation before typing it, and again when you paste the last dictation or a recovered one. That program can do anything with the text, including sending it somewhere else.",
            ],
          },
          {
            p: "Nothing else. Cotorra sends no usage data, no analytics identifiers and no automatic crash reports.",
          },
        ],
      },
      {
        h: "This website",
        blocks: [
          {
            p: 'The public site uses <a href="{analytics}">Vercel Web Analytics</a> to count visits without cookies. The host may log IP addresses, request times and pages visited. The site picks its language from your browser’s language and, when it has no page in it, from the country the request comes from. The demo plays a scripted example and never accesses your microphone.',
          },
        ],
      },
    ],
  },
};

export default en;
