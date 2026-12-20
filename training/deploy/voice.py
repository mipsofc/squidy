"""Single-worker, in-memory transcription for the Squidy desktop on the trusted LAN."""
from http.server import BaseHTTPRequestHandler, HTTPServer
from io import BytesIO
import json
import os
from faster_whisper import WhisperModel
from faster_whisper.audio import decode_audio

model = WhisperModel("./model", device="cpu", compute_type="int8", cpu_threads=3,
                     local_files_only=True)

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        if self.client_address[0] != os.environ["SQUIDY_CLIENT"] or self.path != "/transcribe":
            return self.send_error(403)
        self.connection.settimeout(10)
        try:
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 < size <= 2_000_000:
                return self.send_error(413)
            audio = decode_audio(BytesIO(self.rfile.read(size)))
            if len(audio) > 32 * 16000:
                return self.send_error(413)
        except Exception:
            return self.send_error(400)
        segments, _ = model.transcribe(audio, language="en", beam_size=3,
            vad_filter=True, vad_parameters=dict(min_silence_duration_ms=650),
            condition_on_previous_text=False, temperature=0.0)
        text = " ".join(s.text.strip() for s in segments
                        if s.no_speech_prob < 0.6 and s.avg_logprob > -1.0)
        body = json.dumps({"text": text}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

class Server(HTTPServer):
    def verify_request(self, request, address):
        request.settimeout(10)
        return address[0] == os.environ["SQUIDY_CLIENT"]

Server(("192.168.1.126", 8756), Handler).serve_forever()
