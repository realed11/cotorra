// An invisible field for the ignored Accessibility test. Change only this
// window's controls. Never activate the app, type keys or use the clipboard.
import AppKit

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let frame = NSRect(x: 0, y: 0, width: 420, height: 140)
let window = NSWindow(contentRect: frame, styleMask: [.titled], backing: .buffered, defer: false)
window.alphaValue = 0
window.ignoresMouseEvents = true
window.isExcludedFromWindowsMenu = true
let field = NSTextView(frame: frame)
let secure = NSSecureTextField(frame: NSRect(x: 0, y: 0, width: 400, height: 30))
window.contentView?.addSubview(field)
window.contentView?.addSubview(secure)
window.orderFront(nil)
window.makeKey()
window.makeFirstResponder(field)
field.string = "😀 Mira post hoc. "
field.setSelectedRange(NSRange(location: 9, length: 0))

func reply(_ message: String) {
    print(message)
    fflush(stdout)
}

DispatchQueue.main.async {
    reply("ready")
    DispatchQueue.global().async {
        while let command = readLine() {
            DispatchQueue.main.sync {
                switch command {
                case "prefix":
                    field.string = "😀 Mira Post."
                    field.setSelectedRange(NSRange(location: field.string.utf16.count - 1, length: 0))
                case "edit":
                    field.string = "😀 Mira PostHog."
                    field.setSelectedRange(NSRange(location: field.string.utf16.count, length: 0))
                case "secret":
                    window.makeFirstResponder(secure)
                default:
                    exit(1)
                }
                reply(command)
            }
        }
        exit(0)
    }
}
DispatchQueue.main.asyncAfter(deadline: .now() + 25) { exit(1) }
app.run()
