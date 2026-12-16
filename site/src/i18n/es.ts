import type { Copy } from "./copy";

const es: Copy = {
  title: "Cotorra · Dictado local y de código abierto para Mac",
  description:
    "Una alternativa de código abierto a Wispr Flow y Willow para Mac. Personaliza tu vocabulario, el tono y los modelos de dictado sin conexión.",
  skip: "Saltar al contenido",
  nav: {
    label: "Principal",
    personal: "A tu medida",
    how: "Cómo funciona",
    install: "Instalar",
    faq: "Preguntas",
    privacy: "Privacidad",
    home: "Inicio",
  },
  hero: {
    title: ["Habla.", "Cotorra escribe."],
    lead: [
      "Una alternativa de código abierto a Wispr Flow y Willow.",
      "Gratis, sin cuenta y sin conexión.",
    ],
  },
  actions: {
    download: "Descargar para Mac",
    github: "Ver en GitHub",
  },
  demo: {
    caption: "Ejemplo de dictado. Dices «{spoken}» Cotorra escribe «{written}»",
    hint: ["Mantén", "y habla"],
    spoken:
      "Eh, podemos vernos el martes, no, perdón, el miércoles a las diez y media.",
    written: "Podemos vernos el miércoles a las 10:30.",
  },
  scene: {
    pause: "Pausar la animación",
    play: "Reproducir la animación",
  },
  personal: {
    title: "Tus palabras. Tu forma de escribir.",
    learn: {
      title: "Aprende tus palabras",
      text: "Añade tus nombres y términos. Si corriges uno tras dictarlo, lo aprende.",
      before: "Llama a",
      wrong: "Echeverría",
      right: "Etxeberria",
      after: "",
      notice: "Añadido al vocabulario:",
    },
    fix: {
      title: "Corrige una vez",
      text: "Guarda una corrección y se aplica en cada dictado.",
      from: "Brisa Lab",
      to: "BrisaLab",
      before: "Lanzamos",
      after: "hoy",
    },
    screen: {
      title: "Lee los nombres en pantalla",
      text: "¿Ainoa o Ainhoa? Lo escribe como aparece en tu app, sin capturas de pantalla.",
      name: "Ainhoa",
      surname: "Ruiz",
      before: "Gracias,",
      after: "",
    },
    tone: {
      title: "Un dictado, tres tonos.",
      text: "Mayúsculas y punto final a la medida de cada app. Tus palabras no cambian.",
      legend: "Cambia de app para comparar",
      samples: [
        {
          category: "Correo",
          tone: "Tal como lo dictas",
          text: "Gracias, Marta. Nos vemos mañana.",
        },
        {
          category: "Mensajes de trabajo",
          tone: "Cercano",
          text: "Gracias, Marta. Nos vemos mañana",
        },
        {
          category: "Mensajes personales",
          tone: "Muy informal",
          text: "gracias, marta. nos vemos mañana",
        },
      ],
    },
  },
  format: {
    title: "Da formato con la voz.",
    legend: "Ejemplos",
    parts: [
      {
        title: "Listas",
        text: "Di «primero», «segundo» y «tercero».",
        said: [
          ["Para mañana necesito tres cosas", 1300],
          ["primero, revisar el contrato", 1150],
          ["segundo, llamar al gestor", 1150],
          ["y tercero, enviar la factura", 1250],
        ],
        hold: 3800,
        page: {
          kind: "list",
          intro: "Para mañana necesito tres cosas:",
          items: [
            "Revisar el contrato",
            "Llamar al gestor",
            "Enviar la factura",
          ],
        },
      },
      {
        title: "Párrafos",
        text: "Di «nuevo párrafo» y sigue hablando.",
        said: [
          ["El presupuesto está aprobado", 1300],
          ["«nuevo párrafo»", 1150, true],
          ["empezamos el lunes", 1150],
        ],
        hold: 3600,
        page: {
          kind: "paragraphs",
          first: "El presupuesto está aprobado.",
          second: "Empezamos el lunes.",
        },
      },
      {
        title: "Atajos de texto",
        text: "Di «mi oficina» y escribe la dirección entera.",
        said: [
          ["Nos vemos en", 1100],
          ["«mi oficina»", 1250, true],
        ],
        hold: 3800,
        page: {
          kind: "shortcut",
          before: "Nos vemos en",
          expansion: "Calle Mayor 12, 3.º B",
          after: ".",
        },
      },
    ],
  },
  local: {
    title: "Tu voz se queda en tu Mac.",
    text: "Tu Mac reconoce la voz y limpia el texto. El audio nunca sale de él.",
    facts: [
      "Sin conexión",
      "Sin cuenta",
      "Sin suscripción",
      "Sin límite de palabras",
    ],
    more: "Cómo protege tus datos",
    shotAlt:
      "Ampliar la pantalla Resumen de Cotorra con los dictados recientes",
    shotCaption: "Resumen de Cotorra con datos de ejemplo",
  },
  models: {
    title: "Tú eliges los modelos",
    text: "Cotorra te recomienda una pareja según tus idiomas y tu Mac. Cámbiala en Ajustes cuando quieras.",
    voice: "Tu voz",
    result: "Tu texto",
    speech: {
      title: "Reconoce tu voz",
      models: [
        ["Parakeet Ultra", "Español, inglés y otros 23 idiomas europeos"],
        ["Whisper", "Cubre 100 idiomas"],
      ],
    },
    cleanup: {
      title: "Da forma al texto",
      models: [
        ["Gemma 4 E2B", "Aprovecha tu vocabulario y da formato a listas"],
        ["Spokenly Cleanup 1", "Más ligero y más rápido"],
      ],
    },
  },
  install: {
    title: "Instala Cotorra",
    text: "Gratis, para Mac con Apple Silicon y macOS 14 o posterior.",
    brew: {
      title: "Homebrew",
      text: "Pega esta línea en Terminal.",
      copy: "Copiar",
      copied: "Copiado",
    },
    download: {
      title: "Imagen de disco",
      text: "Ábrela y arrastra Cotorra a Aplicaciones.",
    },
    source: {
      title: "Desde el código",
      text: "Lee el código y compílala tú.",
      link: "Guía de compilación",
    },
    first:
      "La primera vez, Cotorra pide permiso para el micrófono y Accesibilidad, y descarga sus modelos, unos 1,4 GB.",
  },
  faq: {
    title: "Antes de empezar",
    credit:
      'Cotorra es un proyecto independiente basado en <a href="{handy}">Handy</a>, de CJ Pais. Puedes leer, modificar y compartir el código bajo la <a href="{license}">licencia MIT</a>.',
    items: [
      {
        q: "¿Qué Mac necesito?",
        a: "Apple Silicon (M1 o posterior), con macOS 14 o posterior.",
      },
      {
        q: "¿Cuánto espacio ocupan los modelos?",
        a: "Unos 1,4 GB para los modelos habituales en un Mac con menos de 16 GB de memoria, y unos 3,9 GB a partir de 16 GB, donde el modelo de limpieza por defecto es mayor. La configuración puede elegir otro modelo de voz según tus idiomas.",
      },
      {
        q: "¿Qué permisos necesita?",
        a: "Micrófono, para oírte. Accesibilidad, para escribir el texto y leer los nombres que hay cerca del cursor.",
      },
      {
        q: "¿Cómo usa Cotorra el contexto de la app?",
        a: 'Si lo activas, Cotorra usa Accesibilidad para consultar el título de la ventana, el texto junto al cursor y la selección. También busca nombres en el portapapeles. Lo hace en tu Mac, sin capturas de pantalla. Puedes excluir apps o desactivar esta función en Ajustes. <a href="{privacy}">Más sobre privacidad</a>',
      },
      {
        q: "¿En qué idiomas puedo dictar?",
        a: "Parakeet Ultra, el modelo de voz habitual, entiende 25 idiomas europeos, y la configuración elige un modelo para los idiomas que indiques. Cotorra está hecha y probada en español e inglés.",
      },
      {
        q: "¿Cuándo se conecta a internet?",
        a: "Al descargar modelos y al buscar actualizaciones en GitHub. Puedes desactivar las comprobaciones en Ajustes. Si conectas un servicio externo de IA, recibirá el texto cuando uses su atajo. El audio se queda en el Mac.",
      },
      {
        q: "¿Cómo dicto sin mantener pulsada la tecla?",
        a: "Pulsa Fn dos veces para empezar y vuelve a pulsarla para terminar. Si quieres cancelar, pulsa Esc. Los dictados cancelados con voz pueden recuperarse desde el historial.",
      },
      {
        q: "¿Puedo transcribir un archivo?",
        a: "Sí. Arrastra un archivo de audio o vídeo a la ventana de Cotorra. Encontrarás el texto en Dictados.",
      },
    ],
  },
  closing: {
    line: "Gratis y de código abierto, para Mac con Apple Silicon.",
  },
  footer: {
    by: "Hecha por",
    license: "Licencia MIT",
  },
  privacy: {
    title: "Privacidad · Cotorra",
    description:
      "Qué guarda Cotorra en tu Mac, las únicas veces que se conecta a internet y qué registra esta web.",
    heading: "Privacidad",
    lede: "Cotorra no tiene cuenta, ni analíticas, ni servidor propio. Tu audio nunca sale de tu Mac. Tu texto solo sale si configuras una de las dos funciones opcionales que se explican más abajo.",
    sections: [
      {
        h: "Qué se queda en tu Mac",
        blocks: [
          {
            ul: [
              "<strong>Tu audio y tu texto.</strong> El reconocimiento de voz y la limpieza corren en tu Mac. El historial de tus dictados y sus grabaciones se guarda en <code>~/Library/Application Support/dev.cotorra.app</code>. Por defecto se conservan los últimos 200 dictados. Puedes cambiar el límite o elegir un plazo en Ajustes. Si cancelas mientras grabas, Cotorra puede guardar el audio para que lo recuperes si hay al menos un segundo de voz. Los dictados marcados como guardados y las transcripciones de archivos se conservan hasta que los borres.",
              "<strong>Los totales diarios</strong> de palabras y tiempo de voz se conservan aunque borres los dictados. No contienen el texto ni el audio.",
              "<strong>Tu vocabulario, tus atajos y tus ajustes</strong> se guardan en la misma carpeta. Cotorra no cifra los ajustes, el historial ni las grabaciones. Evita compartir la carpeta al pedir ayuda.",
              "<strong>Las claves de proveedores</strong> que añadas se guardan en el Llavero de macOS, cifradas por el sistema. Hasta la versión 0.1.8 quedaban en <code>settings_store.json</code>; las posteriores las pasan al Llavero al abrirse y las quitan de ese archivo. Si el Llavero rechaza alguna, se queda en ese archivo y se vuelve a intentar la próxima vez.",
              "<strong>El registro de la app</strong>, en <code>~/Library/Logs/dev.cotorra.app</code>. Nada lo envía a ningún sitio. Si avisas de un problema, tú eliges qué copiar.",
            ],
          },
        ],
      },
      {
        h: "Qué lee Cotorra mientras dictas",
        blocks: [
          {
            p: "Con el permiso de Accesibilidad, Cotorra mira en qué app estás dictando, el texto que rodea al cursor y los nombres que hay ahí y en el portapapeles. Los usa, en tu Mac, para ajustar los espacios y escribir los nombres como ya están escritos.",
          },
          {
            ul: [
              "En un campo que macOS marca como campo de contraseña, esta lectura se salta el campo y el portapapeles. Sí ve qué app está delante y el título de su ventana.",
              "En los gestores de contraseñas que conoce, como 1Password, Bitwarden, KeePassXC, Contraseñas de Apple y Acceso a Llaveros, y en cualquier app que añadas a la lista en Ajustes, esta lectura no toma nada más que qué app es.",
              "Puedes desactivar esta lectura en Ajustes.",
              "Si corriges una palabra justo después de dictar, Cotorra puede añadirla a tu vocabulario. También es un ajuste, y se queda en tu Mac.",
            ],
          },
          {
            p: "El pegado va aparte de esa lectura, y esos ajustes y listas no lo cambian. Por defecto Cotorra escribe tu texto pegándolo: lee el texto o la imagen que hay en el portapapeles para guardarlos, pone ahí tu dictado, lo pega en la app que está delante y después intenta devolver lo que tenías. Si Cotorra detecta que no hay dónde pegar, deja tu dictado en el portapapeles. Todo eso ocurre en tu Mac.",
          },
        ],
      },
      {
        h: "Cuándo se conecta Cotorra a internet",
        blocks: [
          {
            ul: [
              "<strong>Para descargar modelos.</strong> Los modelos de voz y de limpieza, y un pequeño detector de idioma, vienen por defecto de Hugging Face; algunos modelos de voz antiguos vienen del servidor de archivos de Handy. Esos servidores ven una descarga desde tu dirección IP, como cualquier web, y nada de lo que dictas.",
              "<strong>Para buscar actualizaciones.</strong> Mientras la búsqueda está activa, la app pregunta a GitHub si hay una versión más nueva: al abrirse, cuando activas la búsqueda y cuando tú se lo pides. Si aceptas una actualización, lo comprueba una vez más y la descarga de ahí. Puedes desactivar la búsqueda en Ajustes.",
            ],
          },
        ],
      },
      {
        h: "Dos funciones opcionales que envían texto",
        blocks: [
          { p: "Las dos están apagadas hasta que tú las configures." },
          {
            ul: [
              "<strong>Posprocesado con un proveedor.</strong> Puedes añadir un proveedor como OpenAI o Anthropic, con tu propia clave si la necesita, y una instrucción. Cuando dictas con el atajo de posprocesado, el texto de ese dictado y tu instrucción van a ese proveedor, según sus condiciones. Cotorra también puede pedirle al proveedor su lista de modelos cuando lo eliges en Ajustes o actualizas la lista. Tu audio no se envía.",
              "<strong>Un programa tuyo.</strong> Si pones un programa en <code>~/Library/Application Support/dev.cotorra.app/hooks/transcription</code>, Cotorra le pasa, en tu Mac, el texto de cada dictado antes de escribirlo, y otra vez cuando pegas el último dictado o uno recuperado. Ese programa puede hacer cualquier cosa con el texto, también enviarlo a otro sitio.",
            ],
          },
          {
            p: "Nada más. Cotorra no envía datos de uso, ni identificadores de analítica, ni informes de fallos automáticos.",
          },
        ],
      },
      {
        h: "Esta web",
        blocks: [
          {
            p: 'La web pública usa <a href="{analytics}">Vercel Web Analytics</a> para contar visitas sin cookies. El alojamiento puede registrar la dirección IP, la hora y la página solicitada. La web elige su idioma según el de tu navegador y, si no tiene página en él, según el país desde el que llega la visita. La demostración reproduce un texto de ejemplo y no accede al micrófono.',
          },
        ],
      },
    ],
  },
};

export default es;
