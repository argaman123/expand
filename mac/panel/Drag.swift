// Files dragged from the PC onto the display window become a real drag here, so Finder, Mail or
// Slack take them as they take any drag.
//
// The app moves the pointer and the button (the PC holds its own mouse during its drag, so
// nothing else does). A drag can only begin from a press in a window, so:
//   1. `show`: a small, nearly clear window goes under the point; `drag_shown` once it is up.
//   2. The app presses the button on it: its view begins a drag of file promises, one per file
//      (`drag_started`), and the app moves the pointer to where the PC's is, then lets go.
//   3. Whoever takes the drop asks for the files; they are moved there once the app says they
//      are in (`files`). `drag_ended` says whether anything took them.
// `hide` closes the window and fails what was promised (the PC gave the drag up).
// When this does not happen in time, the app puts the files on the Desktop instead.

import AppKit
import UniformTypeIdentifiers

/// One order from the app: `{"drag": "show" | "files" | "hide", "id": ..., ...}`.
struct DragOrder: Decodable, Equatable {
    var drag: String
    var id: UInt64
    var names: [String]?
    /// The point, in screen points from the top left of the main display.
    var x: Double?
    var y: Double?
    var paths: [String]?
}

/// Decodes a drag order; nil for anything else (a state line).
func decodeDragOrder(_ line: Data) -> DragOrder? {
    try? JSONDecoder().decode(DragOrder.self, from: line)
}

/// The catch window's view: the press the app posts lands here and begins the drag.
private final class CatchView: NSView {
    var pressed: ((NSView, NSEvent) -> Void)?

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        pressed?(self, event)
    }
}

/// The helper's half of a drag. AppKit calls the delegate methods on the main thread (the
/// promises' queue is the main one), so they hop onto the main actor where the state lives.
@MainActor
final class DragCatcher: NSObject, NSDraggingSource, NSFilePromiseProviderDelegate {
    static let shared = DragCatcher()

    /// Where answers go (standard output).
    var output: (Data) -> Void = Bridge.write

    private var window: NSPanel?
    /// The drag the window is for, and its files' names.
    private var current: UInt64 = 0
    private var names: [String] = []
    /// The drag under way, once begun.
    private var dragging: UInt64 = 0
    /// The files that are in, by drag.
    private var ready: [UInt64: [String]] = [:]
    /// What was promised and not yet kept.
    private struct Promise {
        var id: UInt64
        var index: Int
        var url: URL
        var done: (Error?) -> Void
    }
    private var promises: [Promise] = []

    func handle(_ order: DragOrder) {
        switch order.drag {
        case "show":
            show(order.id, names: order.names ?? [], x: order.x ?? 0, y: order.y ?? 0)
        case "files":
            ready[order.id] = order.paths ?? []
            keepPromises()
        case "hide":
            fail(order.id)
            if order.id == current { close() }
        default:
            break
        }
    }

    private func answer(_ action: PanelAction) {
        output(action.line)
    }

    private func show(_ id: UInt64, names: [String], x: Double, y: Double) {
        close()
        current = id
        self.names = names
        let top = NSScreen.screens.first?.frame.maxY ?? 0
        // Small: the drag can't be let go over it (it takes nothing), so only just where it
        // came in.
        let size: CGFloat = 12
        let frame = NSRect(x: x - size / 2, y: top - y - size / 2, width: size, height: size)
        let panel = NSPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.level = .screenSaver
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        panel.isOpaque = false
        panel.hasShadow = false
        // Not quite clear: a fully clear window lets the press through to what is under it.
        panel.backgroundColor = NSColor(white: 1, alpha: 0.01)
        let view = CatchView(frame: NSRect(origin: .zero, size: frame.size))
        view.pressed = { [weak self] view, event in self?.begin(from: view, event: event) }
        panel.contentView = view
        panel.orderFrontRegardless()
        window = panel
        PanelLog.write("drag \(id): catch window up")
        // Once the window server has it, the press may come.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in
            MainActor.assumeIsolated {
                guard let self, self.current == id, self.window != nil else { return }
                self.answer(.dragShown(id: id))
            }
        }
    }

    private func begin(from view: NSView, event: NSEvent) {
        let id = current
        guard !names.isEmpty else {
            answer(.dragEnded(id: id, taken: false))
            close()
            return
        }
        let center = NSPoint(x: view.bounds.midX, y: view.bounds.midY)
        let items: [NSDraggingItem] = names.enumerated().map { index, name in
            let type = UTType(filenameExtension: (name as NSString).pathExtension) ?? .data
            let provider = NSFilePromiseProvider(fileType: type.identifier, delegate: self)
            // Everything the delegate needs travels with the promise.
            provider.userInfo = ["id": NSNumber(value: id), "index": NSNumber(value: index), "name": name] as [String: Any]
            let item = NSDraggingItem(pasteboardWriter: provider)
            let shift = CGFloat(min(index, 4)) * 6
            item.setDraggingFrame(
                NSRect(x: center.x - 32 + shift, y: center.y - 32 - shift, width: 64, height: 64),
                contents: NSWorkspace.shared.icon(for: type))
            return item
        }
        dragging = id
        view.beginDraggingSession(with: items, event: event, source: self)
        PanelLog.write("drag \(id): began with \(items.count) file(s)")
        answer(.dragStarted(id: id))
    }

    private func close() {
        window?.orderOut(nil)
        window = nil
    }

    private func ended(_ operation: NSDragOperation) {
        let id = dragging
        PanelLog.write("drag \(id): ended, \(operation.isEmpty ? "not taken" : "taken")")
        answer(.dragEnded(id: id, taken: !operation.isEmpty))
        if id == current { close() }
        if operation.isEmpty { fail(id) }
    }

    private func promised(_ info: [String: Any], url: URL, done: @escaping (Error?) -> Void) {
        let id = (info["id"] as? NSNumber)?.uint64Value ?? dragging
        let index = (info["index"] as? NSNumber)?.intValue ?? 0
        promises.append(Promise(id: id, index: index, url: url, done: done))
        keepPromises()
    }

    /// Moves every promised file that is in to where it was asked for, off the main thread.
    /// Never over a file already there: that one fails instead.
    private func keepPromises() {
        var waiting: [Promise] = []
        for promise in promises {
            guard let paths = ready[promise.id] else {
                waiting.append(promise)
                continue
            }
            guard paths.indices.contains(promise.index) else {
                promise.done(CocoaError(.fileNoSuchFile))
                continue
            }
            let (from, to, done) = (URL(fileURLWithPath: paths[promise.index]), promise.url, promise.done)
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    do {
                        try FileManager.default.moveItem(at: from, to: to)
                    } catch {
                        try FileManager.default.copyItem(at: from, to: to)
                    }
                    done(nil)
                } catch {
                    done(error)
                }
            }
        }
        promises = waiting
    }

    /// Fails what was promised for drag `id`: its files will not come.
    private func fail(_ id: UInt64) {
        let failed = promises.filter { $0.id == id }
        promises.removeAll { $0.id == id }
        ready[id] = nil
        for promise in failed { promise.done(CocoaError(.userCancelled)) }
    }

    // MARK: NSDraggingSource

    nonisolated func draggingSession(
        _ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext
    ) -> NSDragOperation {
        // Never onto Expand's own windows (the catch window takes nothing).
        context == .outsideApplication ? .copy : []
    }

    nonisolated func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint, operation: NSDragOperation) {
        DispatchQueue.main.async {
            MainActor.assumeIsolated { DragCatcher.shared.ended(operation) }
        }
    }

    // MARK: NSFilePromiseProviderDelegate

    nonisolated func filePromiseProvider(_ provider: NSFilePromiseProvider, fileNameForType fileType: String) -> String {
        ((provider.userInfo as? [String: Any])?["name"] as? String) ?? "file"
    }

    nonisolated func filePromiseProvider(
        _ provider: NSFilePromiseProvider, writePromiseTo url: URL, completionHandler: @escaping (Error?) -> Void
    ) {
        let info = (provider.userInfo as? [String: Any]) ?? [:]
        DispatchQueue.main.async {
            MainActor.assumeIsolated { DragCatcher.shared.promised(info, url: url, done: completionHandler) }
        }
    }

    nonisolated func operationQueue(for filePromiseProvider: NSFilePromiseProvider) -> OperationQueue {
        .main
    }
}
