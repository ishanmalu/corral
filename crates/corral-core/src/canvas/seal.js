// The page's content policy covers every way to send something out but WebRTC. Sites keep it; a page from a
// file (and any blank frame in it) doesn't get it.
if (!/^https?:/.test(location.protocol) && !/^https?:/.test(self.origin)) for (const k of ["RTCPeerConnection", "webkitRTCPeerConnection", "RTCDataChannel", "RTCIceCandidate"]) try { Object.defineProperty(self, k, { value: undefined, writable: false, configurable: false }); } catch { /* already gone */ }
