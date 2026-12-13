<p align="center">
  <img src="src-tauri/icons/128x128.png" width="92" alt="">
</p>
<h1 align="center">Cotorra</h1>
<p align="center">
  <strong>Dictado por voz sin conexión para Mac</strong><br>
  Una alternativa de código abierto a Wispr Flow y Willow.
</p>
<p align="center">
  <a href="https://cotorra-mac.vercel.app/es/">Web</a> ·
  <a href="#instalar">Instalar</a> ·
  <a href="https://cotorra-mac.vercel.app/es/privacidad/">Privacidad</a> ·
  <a href="README.md">English</a>
</p>

Mantén pulsada <kbd>Fn</kbd> y habla en la app que estés usando. Puedes cambiar de idea a mitad de frase. Al soltar la tecla, Cotorra escribe el texto corregido donde dejaste el cursor. Tu Mac reconoce la voz y limpia el texto, incluso sin conexión una vez descargados los modelos.

<p align="center">
  <a href="https://cotorra-mac.vercel.app/es/#demo"><img width="720" src="docs/demo-es.gif" alt="Dictado simulado. La persona cambia el martes por el miércoles y Cotorra escribe «Podemos vernos el miércoles a las 10:30»."></a>
</p>

## Instalar

Gratis, para Mac con Apple Silicon (M1 o posterior) y macOS 14 o posterior. Con [Homebrew](https://brew.sh/):

```sh
brew install --cask realed11/cotorra/cotorra
```

O descarga la [imagen de disco](https://github.com/realed11/cotorra/releases/latest/download/Cotorra.dmg), ábrela y arrastra Cotorra a Aplicaciones. La app está firmada y notarizada por Apple, y ella misma avisa cuando hay una versión nueva. También puedes [compilarla tú](#compilar).

1. Elige tus idiomas y concede los permisos de Micrófono y Accesibilidad para que Cotorra pueda escucharte y escribir.
2. Descarga los modelos. Los habituales ocupan unos 1,4 GB en los Mac con menos de 16 GB de memoria y 3,9 GB en los demás. El tamaño puede variar según los idiomas elegidos.
3. Abre una nota, mantén pulsada <kbd>Fn</kbd>, habla y suelta la tecla. Para dictar sin manos, pulsa <kbd>Fn</kbd> dos veces y vuelve a pulsarla para terminar. Con <kbd>Esc</kbd> cancelas el dictado.

## Prueba a dictar

- **Escribe un mensaje.** Di «Eh, podemos vernos el martes, no, perdón, el miércoles a las diez y media». Cotorra escribe «Podemos vernos el miércoles a las 10:30».
- **Haz una lista.** Di «primero», «segundo» y «tercero» para numerar los puntos. Haz una pausa antes y después de «nueva línea» o «nuevo párrafo» para separar el texto.
- **Enséñale un nombre.** Añádelo a Vocabulario o deja que Cotorra aprenda de los nombres que corriges después de dictar.
- **Reutiliza una frase.** Guarda tu dirección como «mi oficina» en Atajos de texto. También puedes elegir el tono que prefieras para cada tipo de app.
- **Transcribe una grabación.** Arrastra un archivo de audio o vídeo a la ventana. Encontrarás el resultado en Dictados.

<details>
<summary>Ver la pantalla Resumen con datos de ejemplo</summary>

![Resumen de Cotorra con los últimos dictados, las palabras dictadas y la estimación del tiempo ahorrado](site/public/summary-es.png)

</details>

## Compilar

Instala las herramientas de línea de comandos de Xcode, [Rust](https://rustup.rs/), [Bun](https://bun.sh/) y [CMake](https://cmake.org/download/). Después, ejecuta estos comandos en Terminal.

```sh
git clone https://github.com/realed11/cotorra.git
cd cotorra
bun install --frozen-lockfile
scripts/build-llama-server.sh
bun run tauri dev
```

El script compila el servidor local de limpieza. Ejecútalo la primera vez y cuando cambie la versión de llama.cpp fijada en el script. Para volver a abrir la app en desarrollo basta con `bun run tauri dev`. La primera vez es igual que tras [instalarla](#instalar).

## Privacidad

La app no requiere cuenta ni suscripción, no limita las palabras y no envía telemetría. Por defecto conserva en tu Mac los últimos 200 dictados y sus grabaciones. Puede guardar el audio de un dictado cancelado para que puedas recuperarlo. En Ajustes puedes elegir cuánto conservar.

Cotorra se conecta para descargar modelos y buscar actualizaciones. Si configuras un proveedor externo o un programa propio, pueden recibir texto. Consulta [qué guarda, lee y envía Cotorra](https://cotorra-mac.vercel.app/es/privacidad/) antes de compartir registros o cambiar las integraciones.

## Cómo contribuir

[Comunica un fallo o propón una mejora](https://github.com/realed11/cotorra/issues/new). Para problemas de dictado, incluye una frase ficticia, el resultado esperado, el resultado obtenido, el idioma y los modelos elegidos. Evita publicar grabaciones privadas, registros o claves.

Para cambiar el código, consulta la [arquitectura y las convenciones](AGENTS.md). Si corriges un error de limpieza, añade un caso al [banco de pruebas](bench/cleanup/samples.json) y explica en la pull request cómo lo has comprobado.

## Créditos y licencias

Cotorra es una bifurcación de [Handy](https://github.com/cjpais/Handy), de CJ Pais. De Handy proceden el motor de voz, la grabación y la inserción de texto. Cotorra es un proyecto independiente, sin afiliación ni respaldo de Handy.

El código se distribuye bajo la [licencia MIT](LICENSE). Solo se incluye el detector de voz Silero. Los demás modelos se descargan durante la configuración o desde Ajustes. Consulta los [autores, las conversiones y las licencias de cada modelo](README.md#models).
