import type { Copy } from "./copy";

const fr: Copy = {
  title: "Cotorra · Dictée vocale open source et hors ligne pour Mac",
  description:
    "Une alternative open source à Wispr Flow et Willow pour Mac. Choisissez votre vocabulaire, votre style d’écriture et vos modèles de reconnaissance vocale locaux.",
  skip: "Aller au contenu",
  nav: {
    label: "Principale",
    personal: "Sur mesure",
    how: "Comment ça marche",
    install: "Installer",
    faq: "FAQ",
    privacy: "Confidentialité",
    home: "Accueil",
  },
  hero: {
    title: ["Vous parlez.", "Cotorra écrit."],
    lead: [
      "Une alternative open source à Wispr Flow et Willow.",
      "Gratuit, sans compte, hors ligne.",
    ],
  },
  actions: {
    download: "Télécharger pour Mac",
    github: "Voir sur GitHub",
  },
  demo: {
    caption:
      "Exemple de dictée. Vous dites « {spoken} » Cotorra écrit « {written} »",
    hint: ["Maintenez", "et parlez"],
    spoken:
      "Euh, on peut se voir mardi, non, pardon, mercredi à dix heures et demie.",
    written: "On peut se voir mercredi à dix heures et demie.",
  },
  scene: {
    pause: "Mettre l’animation en pause",
    play: "Lire l’animation",
  },
  personal: {
    title: "Vos mots. Votre façon d’écrire.",
    learn: {
      title: "Apprend vos mots",
      text: "Ajoutez vos noms et vos termes. Corrigez-en un après la dictée et Cotorra l’apprend.",
      before: "Appelle",
      wrong: "Thibaut",
      right: "Thibault",
      after: "",
      notice: "Ajouté à votre vocabulaire :",
    },
    fix: {
      title: "Corrigez une seule fois",
      text: "Enregistrez une correction et elle s’applique à chaque dictée.",
      from: "Brisa Lab",
      to: "BrisaLab",
      before: "On lance",
      after: "aujourd’hui",
    },
    screen: {
      title: "Lit les noms à l’écran",
      text: "Catherine ou Katherine ? Cotorra écrit le nom comme votre app l’affiche, sans capture d’écran.",
      name: "Katherine",
      surname: "Ross",
      before: "Merci,",
      after: "",
    },
    tone: {
      title: "Une dictée, trois tons.",
      text: "Majuscules et point final adaptés à chaque app. Vos mots restent les mêmes.",
      legend: "Changez d’app pour comparer",
      samples: [
        {
          category: "E-mail",
          tone: "Tel que dicté",
          text: "Merci, Marta. On se voit demain.",
        },
        {
          category: "Messagerie pro",
          tone: "Décontracté",
          text: "Merci, Marta. On se voit demain",
        },
        {
          category: "Messagerie perso",
          tone: "Très décontracté",
          text: "merci, marta. on se voit demain",
        },
      ],
    },
  },
  format: {
    title: "Mettez en forme à la voix.",
    legend: "Exemples",
    parts: [
      {
        title: "Listes",
        text: "Dites « premièrement », « deuxièmement » et « troisièmement ».",
        said: [
          ["Pour demain j’ai besoin de trois choses", 1300],
          ["premièrement, relire le contrat", 1150],
          ["deuxièmement, appeler le comptable", 1150],
          ["et troisièmement, envoyer la facture", 1250],
        ],
        hold: 3800,
        page: {
          kind: "list",
          intro: "Pour demain j’ai besoin de trois choses :",
          items: [
            "relire le contrat",
            "appeler le comptable",
            "envoyer la facture",
          ],
        },
      },
      {
        title: "Raccourcis de texte",
        text: "Dites « mon adresse » et Cotorra l’écrit en entier.",
        said: [
          ["J’habite", 1100],
          ["« mon adresse »", 1250, true],
        ],
        hold: 3800,
        page: {
          kind: "shortcut",
          before: "J’habite",
          expansion: "12 rue de la Paix, 3e étage",
          after: ".",
        },
      },
    ],
  },
  local: {
    title: "Votre voix reste sur votre Mac.",
    text: "Votre Mac se charge de la reconnaissance vocale et du nettoyage. L’audio ne le quitte jamais.",
    facts: [
      "Fonctionne hors ligne",
      "Sans compte",
      "Sans abonnement",
      "Sans limite de mots",
    ],
    more: "Comment Cotorra traite vos données",
    shotAlt: "Agrandir l’écran Summary de Cotorra avec les dictées récentes",
    shotCaption:
      "L’écran Summary de Cotorra, en anglais, avec des données d’exemple",
  },
  models: {
    title: "Choisissez vos modèles",
    text: "Cotorra propose un duo adapté à vos langues et à votre Mac. Changez l’un ou l’autre dans Settings.",
    voice: "Votre voix",
    result: "Votre texte",
    speech: {
      title: "Reconnaît votre voix",
      models: [
        [
          "Parakeet Ultra",
          "Français, anglais et 23 autres langues européennes",
        ],
        ["Whisper", "Couvre 100 langues"],
      ],
    },
    cleanup: {
      title: "Met le texte en forme",
      models: [
        ["Gemma 4 E2B", "Utilise votre vocabulaire et met en forme les listes"],
        ["Spokenly Cleanup 1", "Plus léger et plus rapide"],
      ],
    },
  },
  install: {
    title: "Installer Cotorra",
    text: "Gratuit, pour les Mac Apple Silicon avec macOS 14 ou version ultérieure.",
    brew: {
      title: "Homebrew",
      text: "Collez cette ligne dans Terminal.",
      copy: "Copier",
      copied: "Copié",
    },
    download: {
      title: "Image disque",
      text: "Ouvrez-la et faites glisser Cotorra dans Applications.",
    },
    source: {
      title: "Depuis le code source",
      text: "Lisez le code et compilez-le vous-même.",
      link: "Guide de compilation",
    },
    first:
      "Au premier lancement, Cotorra demande les autorisations Microphone et Accessibilité et télécharge ses modèles, environ 1,4 Go.",
  },
  faq: {
    title: "Avant de commencer",
    credit:
      'Cotorra est un projet indépendant fondé sur <a href="{handy}">Handy</a>, de CJ Pais. Lisez, modifiez et partagez le code sous <a href="{license}">licence MIT</a>.',
    items: [
      {
        q: "Quels Mac sont compatibles ?",
        a: "Apple Silicon (M1 ou ultérieur), avec macOS 14 ou version ultérieure.",
      },
      {
        q: "Quelle place prennent les modèles ?",
        a: "Environ 1,4 Go pour les modèles habituels sur un Mac de moins de 16 Go de mémoire, et environ 3,9 Go à partir de 16 Go, où le modèle de nettoyage par défaut est plus volumineux. La configuration initiale peut choisir un autre modèle de reconnaissance vocale pour vos langues.",
      },
      {
        q: "Quelles autorisations faut-il accorder à Cotorra ?",
        a: "Microphone, pour vous entendre. Accessibilité, pour saisir le texte et lire les noms près de votre curseur.",
      },
      {
        q: "Comment Cotorra utilise-t-il le contexte de l’app ?",
        a: 'Si cette option est activée, Cotorra passe par Accessibilité pour lire le titre de la fenêtre, le texte près de votre curseur et votre sélection. Il cherche aussi des noms dans le presse-papiers. Tout cela se passe sur votre Mac, sans capture d’écran. Vous pouvez exclure des apps ou désactiver le contexte dans Settings. <a href="{privacy}">En savoir plus sur la confidentialité</a>',
      },
      {
        q: "Dans quelles langues puis-je dicter ?",
        a: "Parakeet Ultra, le modèle de reconnaissance vocale habituel, comprend 25 langues européennes, et la configuration initiale choisit un modèle pour les langues que vous indiquez. Cotorra est développé et testé en espagnol et en anglais. Son interface, ainsi que les commandes vocales pour aller à la ligne ou commencer un nouveau paragraphe, n’existent qu’en anglais et en espagnol.",
      },
      {
        q: "Quand Cotorra se connecte-t-il à Internet ?",
        a: "Pour télécharger des modèles et rechercher des mises à jour sur GitHub. Vous pouvez désactiver la recherche de mises à jour dans Settings. Si vous connectez un service d’IA externe, il reçoit le texte quand vous utilisez son raccourci. L’audio reste sur votre Mac.",
      },
      {
        q: "Comment dicter en mains libres ?",
        a: "Appuyez deux fois sur Fn pour commencer, puis une fois pour terminer. Appuyez sur Esc pour annuler. Vous pouvez récupérer dans votre historique les enregistrements annulés qui contiennent de la parole.",
      },
      {
        q: "Puis-je transcrire un fichier ?",
        a: "Oui. Déposez un fichier audio ou vidéo sur la fenêtre de Cotorra. Vous trouverez la transcription dans Dictations.",
      },
    ],
  },
  closing: {
    line: "Gratuit et open source, pour les Mac Apple Silicon.",
  },
  footer: {
    by: "Créé par",
    license: "Licence MIT",
  },
  privacy: {
    title: "Confidentialité · Cotorra",
    description:
      "Ce que Cotorra conserve sur votre Mac, les seules fois où il se connecte à Internet et ce que ce site web enregistre.",
    heading: "Confidentialité",
    lede: "Cotorra n’a ni compte, ni mesure d’audience, ni serveur propre. Votre audio ne quitte jamais votre Mac. Votre texte ne le quitte que si vous configurez l’une des deux fonctions facultatives décrites ci-dessous.",
    sections: [
      {
        h: "Ce qui reste sur votre Mac",
        blocks: [
          {
            ul: [
              "<strong>Votre audio et votre texte.</strong> La reconnaissance vocale et le nettoyage s’exécutent sur votre Mac. L’historique de vos dictées et de leurs enregistrements est stocké dans <code>~/Library/Application Support/dev.cotorra.app</code>. Par défaut, Cotorra conserve les 200 dernières dictées. Vous pouvez modifier cette limite ou choisir une durée dans Settings. Si vous annulez pendant l’enregistrement, Cotorra peut conserver l’audio pour que vous puissiez le récupérer, s’il contient au moins une seconde de parole. Les dictées sauvegardées et les transcriptions de fichiers restent jusqu’à ce que vous les supprimiez.",
              "<strong>Les totaux quotidiens de mots et de temps de parole</strong> restent après la suppression des dictées. Ces totaux ne contiennent ni texte ni audio.",
              "<strong>Votre vocabulaire, vos raccourcis et vos réglages</strong> se trouvent dans le même dossier. Cotorra ne chiffre ni vos réglages, ni votre historique, ni vos enregistrements. Gardez ce dossier pour vous lorsque vous demandez de l’aide.",
              "<strong>Les clés de fournisseur</strong> que vous ajoutez sont conservées dans le Trousseau de macOS, chiffrées par le système. Jusqu’à la version 0.1.8, elles se trouvaient dans <code>settings_store.json</code> ; les versions suivantes les déplacent dans le Trousseau à l’ouverture et les retirent de ce fichier. Si le Trousseau en refuse une, elle reste dans ce fichier et une nouvelle tentative a lieu à l’ouverture suivante.",
              "<strong>Le journal de l’app</strong>, dans <code>~/Library/Logs/dev.cotorra.app</code>. Rien ne l’envoie où que ce soit. Si vous signalez un problème, vous choisissez ce que vous copiez.",
            ],
          },
        ],
      },
      {
        h: "Ce que Cotorra lit pendant que vous dictez",
        blocks: [
          {
            p: "Avec l’autorisation Accessibilité, Cotorra regarde dans quelle app vous dictez, le texte autour du curseur, ainsi que les noms qui s’y trouvent et ceux du presse-papiers. Il s’en sert, sur votre Mac, pour ajuster les espaces et écrire les noms tels qu’ils sont déjà écrits.",
          },
          {
            ul: [
              "Dans un champ que macOS signale comme champ de mot de passe, cette lecture ignore le champ et le presse-papiers. Elle voit tout de même quelle app est au premier plan et le titre de sa fenêtre.",
              "Dans les gestionnaires de mots de passe que Cotorra connaît, comme 1Password, Bitwarden, KeePassXC, Mots de passe d’Apple et Trousseaux d’accès, et dans toute app que vous ajoutez à la liste dans Settings, cette lecture ne relève rien d’autre que l’app dont il s’agit.",
              "Vous pouvez désactiver cette lecture dans Settings.",
              "Si vous corrigez un mot juste après avoir dicté, Cotorra peut l’ajouter à votre vocabulaire. C’est aussi un réglage, et cela reste sur votre Mac.",
            ],
          },
          {
            p: "Le collage est distinct de cette lecture, et ces réglages et ces listes ne le modifient pas. Par défaut, Cotorra saisit votre texte en le collant : il lit le texte ou l’image du presse-papiers pour les conserver, y place votre dictée, la colle dans l’app au premier plan, puis essaie de remettre ce que vous aviez. Si Cotorra détecte qu’il n’y a nulle part où coller, il laisse votre dictée dans le presse-papiers. Tout cela se passe sur votre Mac.",
          },
        ],
      },
      {
        h: "Quand Cotorra se connecte à Internet",
        blocks: [
          {
            ul: [
              "<strong>Pour télécharger des modèles.</strong> Les modèles de reconnaissance vocale et de nettoyage, ainsi qu’un petit détecteur de langue, viennent par défaut de Hugging Face ; quelques modèles de reconnaissance vocale plus anciens viennent du serveur de fichiers de Handy. Ces serveurs voient un téléchargement depuis votre adresse IP, comme n’importe quel site web, et rien de ce que vous dictez.",
              "<strong>Pour rechercher des mises à jour.</strong> Tant que la recherche de mises à jour est activée, l’app demande à GitHub s’il existe une version plus récente : au démarrage, quand vous activez la recherche et quand vous le demandez. Si vous acceptez une mise à jour, elle vérifie une fois de plus et la télécharge depuis GitHub. Vous pouvez désactiver la recherche dans Settings.",
            ],
          },
        ],
      },
      {
        h: "Deux fonctions facultatives qui envoient du texte",
        blocks: [
          {
            p: "Les deux sont désactivées tant que vous ne les avez pas configurées vous-même.",
          },
          {
            ul: [
              "<strong>Le post-traitement avec un fournisseur.</strong> Vous pouvez ajouter un fournisseur tel qu’OpenAI ou Anthropic, avec votre propre clé s’il en faut une, et un prompt. Quand vous dictez avec le raccourci de post-traitement, le texte de cette dictée et votre prompt sont envoyés à ce fournisseur, selon ses conditions. Cotorra peut aussi demander au fournisseur sa liste de modèles quand vous le choisissez dans Settings ou que vous actualisez la liste. Votre audio n’est pas envoyé.",
              "<strong>Un programme à vous.</strong> Si vous placez un programme à l’emplacement <code>~/Library/Application Support/dev.cotorra.app/hooks/transcription</code>, Cotorra lui transmet, sur votre Mac, le texte de chaque dictée avant de le saisir, puis de nouveau quand vous collez la dernière dictée ou une dictée récupérée. Ce programme peut faire ce qu’il veut du texte, y compris l’envoyer ailleurs.",
            ],
          },
          {
            p: "Rien d’autre. Cotorra n’envoie ni données d’utilisation, ni identifiants de mesure d’audience, ni rapports de plantage automatiques.",
          },
        ],
      },
      {
        h: "Ce site web",
        blocks: [
          {
            p: 'Le site public utilise <a href="{analytics}">Vercel Web Analytics</a> pour compter les visites sans cookies. L’hébergeur peut consigner les adresses IP, l’heure des requêtes et les pages consultées. Le site choisit sa langue d’après celle de votre navigateur et, s’il n’a pas de page dans cette langue, d’après le pays d’où vient la requête. La démo joue un exemple écrit à l’avance et n’accède jamais à votre microphone.',
          },
        ],
      },
    ],
  },
};

export default fr;
