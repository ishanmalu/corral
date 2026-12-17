// corral-voice: hold-to-talk dictation helper for Corral.
// Listens to the microphone with Apple's Speech framework, on device only, and
// prints one JSON object per line: {"partial":…}, {"final":…} or {"error":…}.
// Recording stops when stdin closes (Corral closes it when you let go of the key).
import AVFoundation
import Foundation
import Speech

func say(_ key: String, _ value: String) {
    if let d = try? JSONSerialization.data(withJSONObject: [key: value]), let s = String(data: d, encoding: .utf8) {
        FileHandle.standardOutput.write((s + "\n").data(using: .utf8)!)
    }
}
func fail(_ msg: String) -> Never {
    say("error", msg)
    exit(1)
}

// macOS asks the *responsible* process for privacy permission. Run ourselves
// again as our own responsible process, so the prompt names this helper's usage
// strings (embedded Info.plist) whatever launched us: Corral.app, `tauri dev`, a shell.
@_silgen_name("responsibility_spawnattrs_setdisclaim")
func responsibility_spawnattrs_setdisclaim(_ attrs: UnsafeMutablePointer<posix_spawnattr_t?>, _ disclaim: Int32) -> Int32

if ProcessInfo.processInfo.environment["CORRAL_VOICE_CHILD"] == nil {
    var attr: posix_spawnattr_t?
    posix_spawnattr_init(&attr)
    _ = responsibility_spawnattrs_setdisclaim(&attr, 1)
    let exe = Bundle.main.executablePath ?? CommandLine.arguments[0]
    let args = [exe] + CommandLine.arguments.dropFirst()
    let env = ProcessInfo.processInfo.environment.map { "\($0)=\($1)" } + ["CORRAL_VOICE_CHILD=1"]
    var cargs = args.map { strdup($0) } + [nil]
    var cenv = env.map { strdup($0) } + [nil]
    var pid: pid_t = 0
    if posix_spawn(&pid, exe, nil, &attr, &cargs, &cenv) != 0 { fail("Couldn't start dictation.") }
    var status: Int32 = 0
    waitpid(pid, &status, 0)
    exit((status & 0x7f) == 0 ? (status >> 8) & 0xff : 1)
}

let sema = DispatchSemaphore(value: 0)
var speechOK = false
SFSpeechRecognizer.requestAuthorization { st in
    speechOK = st == .authorized
    sema.signal()
}
sema.wait()
if !speechOK { fail("Speech recognition is not allowed. Turn it on for Corral in System Settings → Privacy & Security → Speech Recognition.") }

var micOK = false
AVCaptureDevice.requestAccess(for: .audio) { ok in
    micOK = ok
    sema.signal()
}
sema.wait()
if !micOK { fail("Microphone access is not allowed. Turn it on for Corral in System Settings → Privacy & Security → Microphone.") }

let locale = CommandLine.arguments.count > 1 ? Locale(identifier: CommandLine.arguments[1]) : Locale.current
guard let recognizer = SFSpeechRecognizer(locale: locale) ?? SFSpeechRecognizer() else { fail("No speech recognizer for this language.") }
guard recognizer.supportsOnDeviceRecognition else {
    fail("On-device dictation isn't available for \(recognizer.locale.identifier). Download it in System Settings → Keyboard → Dictation.")
}

let request = SFSpeechAudioBufferRecognitionRequest()
request.shouldReportPartialResults = true
request.requiresOnDeviceRecognition = true // never leaves the Mac
if #available(macOS 13, *) { request.addsPunctuation = true }

let engine = AVAudioEngine()
let input = engine.inputNode
let format = input.outputFormat(forBus: 0)
if format.sampleRate == 0 { fail("No microphone found.") }
input.installTap(onBus: 0, bufferSize: 1024, format: format) { buf, _ in request.append(buf) }

var last = ""
var finished = false
let lock = NSLock()
func finish() {
    lock.lock()
    defer { lock.unlock() }
    if finished { return }
    finished = true
    say("final", last)
    exit(0)
}

let task = recognizer.recognitionTask(with: request) { result, error in
    if let r = result {
        last = r.bestTranscription.formattedString
        if r.isFinal { finish() } else { say("partial", last) }
    } else if error != nil {
        finish() // "no speech" and cancellations end with whatever we have
    }
}
_ = task

engine.prepare()
do { try engine.start() } catch { fail("Couldn't start the microphone: \(error.localizedDescription)") }
say("ready", "")

// Stop when Corral closes our stdin, then give the recognizer a moment to finalize.
Thread.detachNewThread {
    while readLine() != nil {}
    DispatchQueue.main.async {
        engine.stop()
        input.removeTap(onBus: 0)
        request.endAudio()
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.5) { finish() }
    }
}
// Hard cap: a stuck key never records forever.
DispatchQueue.main.asyncAfter(deadline: .now() + 120) {
    engine.stop()
    request.endAudio()
    DispatchQueue.main.asyncAfter(deadline: .now() + 2.5) { finish() }
}
RunLoop.main.run()
