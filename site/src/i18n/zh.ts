import type { Copy } from "./copy";

const zh: Copy = {
  title: "Cotorra · 开源、离线的 Mac 语音听写",
  description:
    "Wispr Flow 和 Willow 的开源替代品，适用于 Mac。支持离线听写，语音模型在本地运行。",
  skip: "跳到主要内容",
  nav: {
    label: "主导航",
    personal: "个性化",
    how: "工作原理",
    install: "安装",
    faq: "常见问题",
    privacy: "隐私",
    home: "首页",
  },
  hero: {
    title: ["你来说。", "Cotorra 来写。"],
    lead: [
      "Wispr Flow 和 Willow 的开源替代品。",
      "免费，无需账号，可离线使用。",
    ],
  },
  actions: {
    download: "下载 Mac 版",
    github: "在 GitHub 上查看",
  },
  demo: {
    caption: "听写示例。你说：“{spoken}”Cotorra 写下：“{written}”",
    hint: ["按住", "说话"],
    spoken: "我们周三上午十点半见。",
    written: "我们周三上午十点半见。",
  },
  scene: {
    pause: "暂停动画",
    play: "播放动画",
  },
  local: {
    title: "你的声音留在你的 Mac 上。",
    text: "语音识别在你的 Mac 上运行。音频绝不会离开这台 Mac。",
    facts: ["可离线使用", "无需账号", "无需订阅", "不限字数"],
    more: "Cotorra 如何处理你的数据",
    shotAlt: "放大 Cotorra 的 Summary 界面，其中有最近的听写记录",
    shotCaption: "Cotorra 的 Summary 界面（英文界面，示例数据）",
  },
  models: {
    title: "模型由你选",
    text: "Cotorra 会根据你的语言和你的 Mac 推荐一个语音模型。你可以在 Settings 中更换。",
    voice: "你的声音",
    result: "你的文字",
    speech: {
      title: "识别你的声音",
      models: [
        ["Qwen3-ASR 0.6B", "推荐用于中文"],
        ["Fun-ASR Nano", "速度更快"],
      ],
    },
  },
  install: {
    title: "安装 Cotorra",
    text: "免费，适用于搭载 Apple Silicon、运行 macOS 14 或更高版本的 Mac。",
    brew: {
      title: "Homebrew",
      text: "把这一行粘贴到“终端”中。",
      copy: "复制",
      copied: "已复制",
    },
    download: {
      title: "磁盘映像",
      text: "打开后，把 Cotorra 拖到“应用程序”文件夹。",
    },
    source: {
      title: "从源码构建",
      text: "阅读代码，自己动手构建。",
      link: "构建指南",
    },
    first: "首次启动时，Cotorra 会请求麦克风和辅助功能权限，并下载模型。",
  },
  faq: {
    title: "开始之前",
    credit:
      'Cotorra 是一个独立项目，基于 CJ Pais 的 <a href="{handy}">Handy</a> 构建。你可以依据 <a href="{license}">MIT 许可证</a>阅读、修改和分享代码。',
    items: [
      {
        q: "支持哪些 Mac？",
        a: "搭载 Apple Silicon（M1 或后续芯片）的 Mac，运行 macOS 14 或更高版本。",
      },
      {
        q: "模型需要多少空间？",
        a: "在内存不足 16 GB 的 Mac 上，为中文推荐的模型约占 1.5 GB；内存为 16 GB 或以上时约占 4 GB，因为此时默认的文本整理模型更大。如果你还选了其他语言，初次设置时可能会选用另一个语音模型。",
      },
      {
        q: "Cotorra 需要哪些权限？",
        a: "麦克风，用来听你说话。辅助功能，用来输入文字，并读取光标附近的内容。",
      },
      {
        q: "Cotorra 如何使用 App 的上下文？",
        a: '开启时，Cotorra 会通过辅助功能读取窗口标题、光标附近的文字和你选中的内容，还会在剪贴板中查找名字。这些都在你的 Mac 上进行，不会截屏。你可以在 Settings 中排除某些 App，或关闭这项功能。<a href="{privacy}">进一步了解隐私</a>',
      },
      {
        q: "可以用哪些语言听写？",
        a: "初次设置时，Cotorra 会根据你选择的语言挑选语音模型：选择中文时，它推荐 Qwen3-ASR 0.6B。用中文听写时，Cotorra 输入的就是语音模型听到的内容：去除语气词、处理改口的文本整理是以西班牙语和英语开发和测试的，目前还不会处理中文文本。Cotorra 的界面，以及用于换行或另起一段的语音指令，只有英语和西班牙语版本。",
      },
      {
        q: "Cotorra 什么时候联网？",
        a: "下载模型时，以及在 GitHub 上检查更新时。你可以在 Settings 中关闭更新检查。如果你接入了外部 AI 服务，在你使用它的快捷键时，它会收到文字。音频留在你的 Mac 上。",
      },
      {
        q: "不按住按键，怎么听写？",
        a: "连按两下 Fn 开始，再按一下结束。按 Esc 取消。已取消但含有语音的录音，可以从历史记录中恢复。",
      },
      {
        q: "可以转写文件吗？",
        a: "可以。把音频或视频文件拖到 Cotorra 窗口上，转写结果在 Dictations 中。",
      },
    ],
  },
  closing: {
    line: "免费、开源，适用于搭载 Apple Silicon 的 Mac。",
  },
  footer: {
    by: "作者",
    license: "MIT 许可证",
  },
  privacy: {
    title: "隐私 · Cotorra",
    description:
      "Cotorra 在你的 Mac 上保存什么，仅在哪些时候联网，以及本网站记录什么。",
    heading: "隐私",
    lede: "Cotorra 没有账号，没有统计分析，也没有自己的服务器。你的音频绝不会离开你的 Mac。只有当你设置了下文所述两项可选功能中的一项时，你的文字才会离开这台 Mac。",
    sections: [
      {
        h: "哪些内容留在你的 Mac 上",
        blocks: [
          {
            ul: [
              "<strong>你的音频和你的文字。</strong>语音识别和文本整理都在你的 Mac 上运行。听写历史及其录音保存在 <code>~/Library/Application Support/dev.cotorra.app</code>。默认情况下，Cotorra 保留最近 200 条听写。你可以在 Settings 中更改上限，或选择一个时间期限。如果你在录音时取消，只要其中至少有一秒语音，Cotorra 可以保留这段音频以便恢复。文件转写和标记为已保存的听写会一直保留，直到你删除它们。",
              "<strong>每日字数和说话时长</strong>在你删除听写后仍会保留。这些统计数据既不包含文字，也不包含音频。",
              "<strong>你的词汇表、快捷短语和设置</strong>保存在同一个文件夹中。Cotorra 不会加密你的设置、历史记录和录音。寻求帮助时，请不要把这个文件夹分享出去。",
              "你添加的<strong>服务商密钥</strong>保存在 macOS 钥匙串中，由系统加密。在 0.1.8 及更早版本中，它们存放在 <code>settings_store.json</code>；之后的版本会在打开时把它们移入钥匙串，并从该文件中删除。如果钥匙串拒绝某个密钥，它会留在该文件中，下次打开时再试。",
              "<strong>App 的日志</strong>，位于 <code>~/Library/Logs/dev.cotorra.app</code>。它不会被发送到任何地方。如果你报告问题，复制哪些内容由你决定。",
            ],
          },
        ],
      },
      {
        h: "听写时 Cotorra 读取什么",
        blocks: [
          {
            p: "有了辅助功能权限，Cotorra 会查看你正在哪个 App 中听写、光标周围的文字，以及其中和剪贴板上的名字。它在你的 Mac 上使用这些信息，用来调整空格，并按名字已有的写法来书写。",
          },
          {
            ul: [
              "在 macOS 标记为密码框的输入框中，这项读取会跳过该输入框和剪贴板。它仍然能看到哪个 App 在前台，以及该 App 窗口的标题。",
              "在它认识的密码管理器（如 1Password、Bitwarden、KeePassXC、Apple 的“密码”和“钥匙串访问”）中，以及在你添加到 Settings 中列表的任何 App 中，这项读取只获取这是哪个 App，别的什么都不取。",
              "你可以在 Settings 中关闭这项读取。",
              "如果你在听写后立刻改正了某个词，Cotorra 可以把它加入你的词汇表。这也是一项设置，而且它留在你的 Mac 上。",
            ],
          },
          {
            p: "粘贴与这项读取是分开的，上述设置和列表不会改变它。默认情况下，Cotorra 通过粘贴来输入你的文字：它读取剪贴板上的文字或图片以便保留，把你的听写内容放到剪贴板上，粘贴到前台的 App 中，然后尝试把你原有的内容放回去。如果 Cotorra 检测到没有可粘贴的地方，就会把你的听写内容留在剪贴板上。这一切都发生在你的 Mac 上。",
          },
        ],
      },
      {
        h: "Cotorra 何时联网",
        blocks: [
          {
            ul: [
              "<strong>下载模型时。</strong>语音模型、文本整理模型和一个小型语言检测器默认来自 Hugging Face；少数较旧的语音模型来自 Handy 的文件服务器。和任何网站一样，这些服务器会看到一次来自你 IP 地址的下载，但看不到任何与你听写内容有关的信息。",
              "<strong>检查更新时。</strong>在更新检查开启期间，App 会向 GitHub 询问是否有新版本：启动时、你开启检查时，以及你主动要求时。如果你接受更新，它会再检查一次，并从那里下载。你可以在 Settings 中关闭检查。",
            ],
          },
        ],
      },
      {
        h: "两项会发送文字的可选功能",
        blocks: [
          { p: "在你自己设置之前，这两项功能都是关闭的。" },
          {
            ul: [
              "<strong>通过服务商进行后处理。</strong>你可以添加 OpenAI 或 Anthropic 这样的服务商（如果它需要密钥，就用你自己的密钥），以及一条提示词。当你用后处理快捷键听写时，那次听写的文字和你的提示词会发送给该服务商，并适用其条款。当你在 Settings 中选择该服务商或刷新列表时，Cotorra 还可能向它请求模型列表。你的音频不会被发送。",
              "<strong>你自己的钩子程序。</strong>如果你在 <code>~/Library/Application Support/dev.cotorra.app/hooks/transcription</code> 放置一个程序，Cotorra 会在你的 Mac 上，在输入每条听写之前把它的文字交给这个程序；当你粘贴最近一条听写或一条恢复的听写时，会再交一次。这个程序可以对这些文字做任何事，包括把它们发送到别处。",
            ],
          },
          {
            p: "仅此而已。Cotorra 不发送使用数据，不发送统计分析标识符，也不发送自动崩溃报告。",
          },
        ],
      },
      {
        h: "本网站",
        blocks: [
          {
            p: '公开网站使用 <a href="{analytics}">Vercel Web Analytics</a> 统计访问量，不使用 Cookie。托管服务商可能会记录 IP 地址、请求时间和访问的页面。网站会根据你浏览器的语言选择页面语言；如果没有这种语言的页面，则根据请求来自的国家或地区来选择。演示播放的是预先编写的示例，绝不会访问你的麦克风。',
          },
        ],
      },
    ],
  },
};

export default zh;
