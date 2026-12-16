import type { Copy } from "./copy";

// Brazilian Portuguese.
const pt: Copy = {
  title: "Cotorra · Ditado por voz open source e offline para Mac",
  description:
    "Uma alternativa open source ao Wispr Flow e ao Willow para Mac. Escolha seu vocabulário, seu estilo de escrita e seus modelos locais de reconhecimento de voz.",
  skip: "Ir para o conteúdo",
  nav: {
    label: "Principal",
    personal: "Do seu jeito",
    how: "Como funciona",
    install: "Instalar",
    faq: "Perguntas",
    privacy: "Privacidade",
    home: "Início",
  },
  hero: {
    title: ["Você fala.", "O Cotorra escreve."],
    lead: [
      "Uma alternativa open source ao Wispr Flow e ao Willow.",
      "Grátis, sem conta e offline.",
    ],
  },
  actions: {
    download: "Baixar para Mac",
    github: "Ver no GitHub",
  },
  demo: {
    caption:
      "Exemplo de ditado. Você diz “{spoken}” O Cotorra escreve “{written}”",
    hint: ["Segure", "e fale"],
    spoken:
      "Hmm, podemos nos ver na terça, não, desculpa, na quarta às dez e meia.",
    written: "Podemos nos ver na quarta às dez e meia.",
  },
  scene: {
    pause: "Pausar a animação",
    play: "Reproduzir a animação",
  },
  personal: {
    title: "Suas palavras. Seu jeito de escrever.",
    learn: {
      title: "Aprende suas palavras",
      text: "Adicione seus nomes e termos. Corrija um depois de ditar e o Cotorra aprende.",
      before: "Liga para o",
      wrong: "Luís",
      right: "Luiz",
      after: "",
      notice: "Adicionado ao seu vocabulário:",
    },
    fix: {
      title: "Corrija uma vez só",
      text: "Salve uma correção e ela vale para todos os ditados.",
      from: "Brisa Lab",
      to: "BrisaLab",
      before: "Lançamos o",
      after: "hoje",
    },
    screen: {
      title: "Lê os nomes na tela",
      text: "Tiago ou Thiago? O Cotorra escreve o nome como aparece no seu app, sem capturas de tela.",
      name: "Thiago",
      surname: "Rocha",
      before: "Obrigado,",
      after: "",
    },
    tone: {
      title: "Um ditado, três tons.",
      text: "Maiúsculas e ponto final adaptados a cada app. Suas palavras continuam as mesmas.",
      legend: "Troque de app para comparar",
      samples: [
        {
          category: "E-mail",
          tone: "Como você dita",
          text: "Obrigado, Marta. A gente se vê amanhã.",
        },
        {
          category: "Chat de trabalho",
          tone: "Casual",
          text: "Obrigado, Marta. A gente se vê amanhã",
        },
        {
          category: "Chat pessoal",
          tone: "Bem casual",
          text: "obrigado, marta. a gente se vê amanhã",
        },
      ],
    },
  },
  format: {
    title: "Formate com a voz.",
    legend: "Exemplos",
    parts: [
      {
        title: "Listas",
        text: "Diga “primeiro”, “segundo” e “terceiro”.",
        said: [
          ["Para amanhã preciso de três coisas", 1300],
          ["primeiro, revisar o contrato", 1150],
          ["segundo, ligar para o contador", 1150],
          ["e terceiro, enviar a fatura", 1250],
        ],
        hold: 3800,
        page: {
          kind: "list",
          intro: "Para amanhã preciso de três coisas:",
          items: [
            "Revisar o contrato",
            "Ligar para o contador",
            "Enviar a fatura",
          ],
        },
      },
      {
        title: "Atalhos de texto",
        text: "Diga “minha rua” e o Cotorra escreve o endereço completo.",
        said: [
          ["Eu moro na", 1100],
          ["“minha rua”", 1250, true],
        ],
        hold: 3800,
        page: {
          kind: "shortcut",
          before: "Eu moro na",
          expansion: "Rua das Flores, 120, apto. 32",
          after: ".",
        },
      },
    ],
  },
  local: {
    title: "Sua voz fica no seu Mac.",
    text: "Seu Mac cuida do reconhecimento de voz e da limpeza do texto. O áudio nunca sai dele.",
    facts: [
      "Funciona offline",
      "Sem conta",
      "Sem assinatura",
      "Sem limite de palavras",
    ],
    more: "Como o Cotorra trata seus dados",
    shotAlt: "Ampliar a tela Summary do Cotorra com os ditados recentes",
    shotCaption: "A tela Summary do Cotorra, em inglês, com dados de exemplo",
  },
  models: {
    title: "Escolha seus modelos",
    text: "O Cotorra sugere uma dupla para seus idiomas e seu Mac. Troque qualquer um dos dois em Settings.",
    voice: "Sua voz",
    result: "Seu texto",
    speech: {
      title: "Reconhece sua voz",
      models: [
        ["Parakeet Ultra", "Português, inglês e mais 23 idiomas europeus"],
        ["Whisper", "Cobre 100 idiomas"],
      ],
    },
    cleanup: {
      title: "Dá forma ao texto",
      models: [
        ["Gemma 4 E2B", "Usa seu vocabulário e formata as listas"],
        ["Spokenly Cleanup 1", "Mais leve e mais rápido"],
      ],
    },
  },
  install: {
    title: "Instale o Cotorra",
    text: "Grátis, para Macs com Apple Silicon e macOS 14 ou posterior.",
    brew: {
      title: "Homebrew",
      text: "Cole esta linha no Terminal.",
      copy: "Copiar",
      copied: "Copiado",
    },
    download: {
      title: "Imagem de disco",
      text: "Abra a imagem e arraste o Cotorra para Aplicativos.",
    },
    source: {
      title: "A partir do código-fonte",
      text: "Leia o código e compile você mesmo.",
      link: "Guia de compilação",
    },
    first:
      "Ao abrir pela primeira vez, o Cotorra pede as permissões de Microfone e Acessibilidade e baixa os modelos, cerca de 1,4 GB.",
  },
  faq: {
    title: "Antes de começar",
    credit:
      'O Cotorra é um projeto independente baseado no <a href="{handy}">Handy</a>, de CJ Pais. Leia, modifique e compartilhe o código sob a <a href="{license}">licença MIT</a>.',
    items: [
      {
        q: "Quais Macs são compatíveis?",
        a: "Apple Silicon (M1 ou posterior), com macOS 14 ou posterior.",
      },
      {
        q: "Quanto espaço os modelos ocupam?",
        a: "Cerca de 1,4 GB para os modelos habituais em um Mac com menos de 16 GB de memória, e cerca de 3,9 GB a partir de 16 GB, quando o modelo de limpeza padrão é maior. A configuração inicial pode escolher outro modelo de reconhecimento de voz para seus idiomas.",
      },
      {
        q: "De quais permissões o Cotorra precisa?",
        a: "Microfone, para ouvir você. Acessibilidade, para digitar o texto e ler os nomes perto do cursor.",
      },
      {
        q: "Como o Cotorra usa o contexto do app?",
        a: 'Se essa opção estiver ativada, o Cotorra usa a Acessibilidade para ler o título da janela, o texto perto do cursor e sua seleção. Também procura nomes na área de transferência. Tudo isso acontece no seu Mac, sem capturas de tela. Você pode deixar apps de fora ou desativar o contexto em Settings. <a href="{privacy}">Saiba mais sobre privacidade</a>',
      },
      {
        q: "Em quais idiomas posso ditar?",
        a: "O Parakeet Ultra, o modelo de voz habitual, entende 25 idiomas europeus, entre eles o português, e a configuração inicial escolhe um modelo para os idiomas que você indicar. O Cotorra é desenvolvido e testado em espanhol e inglês. A interface e os comandos de voz para mudar de linha ou começar um novo parágrafo só existem em inglês e espanhol.",
      },
      {
        q: "Quando o Cotorra se conecta à internet?",
        a: "Para baixar modelos e procurar atualizações no GitHub. Você pode desativar a busca por atualizações em Settings. Se você conectar um serviço de IA externo, ele recebe o texto quando você usa o atalho dele. O áudio fica no seu Mac.",
      },
      {
        q: "Como ditar sem segurar a tecla?",
        a: "Pressione Fn duas vezes para começar e mais uma vez para terminar. Pressione Esc para cancelar. Você pode recuperar no histórico as gravações canceladas que contêm fala.",
      },
      {
        q: "Posso transcrever um arquivo?",
        a: "Sim. Arraste um arquivo de áudio ou vídeo para a janela do Cotorra. A transcrição fica em Dictations.",
      },
    ],
  },
  closing: {
    line: "Grátis e open source, para Macs com Apple Silicon.",
  },
  footer: {
    by: "Criado por",
    license: "Licença MIT",
  },
  privacy: {
    title: "Privacidade · Cotorra",
    description:
      "O que o Cotorra guarda no seu Mac, as únicas vezes em que se conecta à internet e o que este site registra.",
    heading: "Privacidade",
    lede: "O Cotorra não tem conta, nem análise de uso, nem servidor próprio. Seu áudio nunca sai do seu Mac. Seu texto só sai se você configurar um dos dois recursos opcionais descritos abaixo.",
    sections: [
      {
        h: "O que fica no seu Mac",
        blocks: [
          {
            ul: [
              "<strong>Seu áudio e seu texto.</strong> O reconhecimento de voz e a limpeza rodam no seu Mac. O histórico dos seus ditados e das gravações fica em <code>~/Library/Application Support/dev.cotorra.app</code>. Por padrão, o Cotorra guarda os últimos 200 ditados. Você pode mudar esse limite ou escolher um período em Settings. Se você cancelar durante a gravação, o Cotorra pode guardar o áudio para você recuperá-lo, desde que ele tenha pelo menos um segundo de fala. Os ditados salvos e as transcrições de arquivos ficam até você apagá-los.",
              "<strong>Os totais diários de palavras e de tempo de fala</strong> continuam guardados depois que você apaga os ditados. Esses totais não contêm texto nem áudio.",
              "<strong>Seu vocabulário, seus atalhos e seus ajustes</strong> ficam na mesma pasta. O Cotorra não criptografa seus ajustes, nem seu histórico, nem suas gravações. Não compartilhe essa pasta ao pedir ajuda.",
              "<strong>As chaves de provedores</strong> que você adicionar ficam nas Chaves do macOS, criptografadas pelo sistema. Até a versão 0.1.8 elas ficavam em <code>settings_store.json</code>; as versões seguintes as movem para as Chaves ao abrir e as retiram desse arquivo. Se as Chaves recusarem alguma, ela fica nesse arquivo e uma nova tentativa é feita na próxima vez.",
              "<strong>O log do app</strong>, em <code>~/Library/Logs/dev.cotorra.app</code>. Ele não é enviado para lugar nenhum. Se você relatar um problema, é você quem escolhe o que copiar.",
            ],
          },
        ],
      },
      {
        h: "O que o Cotorra lê enquanto você dita",
        blocks: [
          {
            p: "Com a permissão de Acessibilidade, o Cotorra vê em qual app você está ditando, o texto ao redor do cursor e os nomes que aparecem ali e na área de transferência. Ele usa isso, no seu Mac, para ajustar os espaços e escrever os nomes como já estão escritos.",
          },
          {
            ul: [
              "Em um campo que o macOS marca como campo de senha, essa leitura ignora o campo e a área de transferência. Ainda assim, ela vê qual app está em primeiro plano e o título da janela dele.",
              "Nos gerenciadores de senhas que o Cotorra conhece, como 1Password, Bitwarden, KeePassXC, Senhas da Apple e Acesso às Chaves, e em qualquer app que você adicionar à lista em Settings, essa leitura não obtém nada além de qual é o app.",
              "Você pode desativar essa leitura em Settings.",
              "Se você corrigir uma palavra logo depois de ditar, o Cotorra pode adicioná-la ao seu vocabulário. Isso também é um ajuste, e fica no seu Mac.",
            ],
          },
          {
            p: "A colagem do texto é separada dessa leitura, e esses ajustes e listas não a alteram. Por padrão, o Cotorra insere seu texto colando: lê o texto ou a imagem da área de transferência para guardá-los, coloca seu ditado nela, cola no app em primeiro plano e depois tenta devolver o que você tinha. Se o Cotorra perceber que não há onde colar, ele deixa seu ditado na área de transferência. Tudo isso acontece no seu Mac.",
          },
        ],
      },
      {
        h: "Quando o Cotorra se conecta à internet",
        blocks: [
          {
            ul: [
              "<strong>Para baixar modelos.</strong> Os modelos de reconhecimento de voz e de limpeza, além de um pequeno detector de idioma, vêm por padrão do Hugging Face; alguns modelos de voz mais antigos vêm do servidor de arquivos do Handy. Esses servidores veem um download a partir do seu endereço IP, como qualquer site, e nada sobre o que você dita.",
              "<strong>Para procurar atualizações.</strong> Enquanto a busca por atualizações estiver ativada, o app pergunta ao GitHub se existe uma versão mais nova: ao iniciar, quando você ativa a busca e quando você pede. Se você aceitar uma atualização, ele verifica mais uma vez e baixa a atualização de lá. Você pode desativar a busca em Settings.",
            ],
          },
        ],
      },
      {
        h: "Dois recursos opcionais que enviam texto",
        blocks: [
          {
            p: "Os dois ficam desativados até você mesmo configurá-los.",
          },
          {
            ul: [
              "<strong>Pós-processamento com um provedor.</strong> Você pode adicionar um provedor como a OpenAI ou a Anthropic, com sua própria chave se for necessária, e um prompt. Quando você dita com o atalho de pós-processamento, o texto desse ditado e seu prompt são enviados a esse provedor, de acordo com os termos dele. O Cotorra também pode pedir ao provedor a lista de modelos quando você o escolhe em Settings ou atualiza a lista. Seu áudio não é enviado.",
              "<strong>Um programa seu.</strong> Se você colocar um programa em <code>~/Library/Application Support/dev.cotorra.app/hooks/transcription</code>, o Cotorra passa a ele, no seu Mac, o texto de cada ditado antes de inseri-lo, e de novo quando você cola o último ditado ou um ditado recuperado. Esse programa pode fazer o que quiser com o texto, inclusive enviá-lo para outro lugar.",
            ],
          },
          {
            p: "Nada mais. O Cotorra não envia dados de uso, identificadores de análise nem relatórios automáticos de falhas.",
          },
        ],
      },
      {
        h: "Este site",
        blocks: [
          {
            p: 'O site público usa o <a href="{analytics}">Vercel Web Analytics</a> para contar visitas sem cookies. O serviço de hospedagem pode registrar endereços IP, o horário das requisições e as páginas visitadas. O site escolhe o idioma com base no idioma do seu navegador e, se não tiver página nesse idioma, no país de onde vem a requisição. A demonstração reproduz um exemplo escrito de antemão e nunca acessa seu microfone.',
          },
        ],
      },
    ],
  },
};

export default pt;
