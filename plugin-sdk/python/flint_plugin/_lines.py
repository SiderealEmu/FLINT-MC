"""The network, for hosts and ports that the server's owner allows in flint.toml: web requests, web
sockets, and TCP lines for protocols of a plugin's own."""

import json as _json
from collections import deque
from collections.abc import Mapping

from . import server
from ._loop import arrived, loop, wait_for
from .types import Err, SocketEvent, SocketMessage, TcpEvent


class Response:
    """What a web service answered."""

    def __init__(self, url: str, status: int, headers: list, body: bytes):
        self.url = url
        self.status = status
        #: By their names in small letters.
        self.headers = {}
        for name, value in headers:
            name = name.lower()
            self.headers[name] = f"{self.headers[name]}, {value}" if name in self.headers else value
        self.body = body

    @property
    def ok(self) -> bool:
        """The status is one of 200 to 299."""
        return 200 <= self.status < 300

    @property
    def text(self) -> str:
        return self.body.decode("utf-8", "replace")

    def json(self):
        return _json.loads(self.body)

    def __repr__(self) -> str:
        return f"Response({self.url!r}, {self.status})"


async def fetch(url: str, *, method: str = "GET", headers: Mapping[str, str] | None = None, body=None, timeout: float | None = None) -> Response:
    """A web request: `news = (await fetch("https://example.com/news.json")).json()`. A dict or a list
    as `body` is sent as JSON; `timeout` is in seconds (10, and at most 60). A `ConnectionError` if no answer comes."""
    given = {**(headers or {})}
    if isinstance(body, (dict, list)) and not any(name.lower() == "content-type" for name in given):
        given["Content-Type"] = "application/json"
    request = {"method": method.upper(), "url": url, "headers": given, "body": body, "timeout_ms": None if timeout is None else round(timeout * 1000)}
    response = await wait_for("http", server.http_send(request))
    response.url = url
    return response


def http_news(request: int, response) -> bool:
    if isinstance(response, Err):
        return arrived("http", request, error=ConnectionError(response.value))
    answer = response.value
    return arrived("http", request, Response("", answer.status, answer.headers, answer.body))


class _Reader:
    """Things that come in the order they were sent, and who waits for them."""

    def __init__(self):
        self._readers = deque()
        #: Why it is over; None as long as it is not.
        self.closed = None

    def _want(self, look):
        future = loop.create_future()
        self._readers.append((look, future))
        self._serve()
        return future

    def _serve(self):
        while self._readers:
            look, future = self._readers[0]
            found = None if future.done() else look()
            if found is None and self.closed is None and not future.done():
                return
            self._readers.popleft()
            if not future.done():
                future.set_result(found)

    def _over(self, why: str):
        self.closed = why
        self._serve()


class WebSocket(_Reader):
    """A web socket that is open. `async for message in socket` goes on until it is closed."""

    def __init__(self, url: str, number: int):
        super().__init__()
        self.url = url
        #: The code it was closed with.
        self.code = None
        self._number = number
        self._messages = deque()

    def send(self, data: str | bytes) -> None:
        """At most 1 MiB. A dict or a list goes as JSON."""
        if isinstance(data, (dict, list)):
            data = _json.dumps(data, ensure_ascii=False)
        server.socket_send(self._number, SocketMessage.Text(data) if isinstance(data, str) else SocketMessage.Data(data))

    async def read(self) -> str | bytes | None:
        """The next message, once there is one. None: the socket is closed."""
        return await self._want(lambda: self._messages.popleft() if self._messages else None)

    def close(self, code: int = 1000, reason: str = "") -> None:
        if self.closed is None:
            server.socket_close(self._number, code, reason)

    def __aiter__(self):
        return self

    async def __anext__(self):
        if (message := await self.read()) is None:
            raise StopAsyncIteration
        return message


_sockets = {}


async def websocket(url: str, headers: Mapping[str, str] | None = None) -> WebSocket:
    """Opens a web socket and waits until it is there. A `ConnectionError` if it does not come about."""
    number = server.socket_open(url, headers or {})
    _sockets[number] = WebSocket(url, number)
    await wait_for("socket", number)
    return _sockets[number]


def socket_news(number: int, event) -> bool:
    socket = _sockets.get(number)
    if not socket:
        return False
    match event:
        case SocketEvent.OPEN:
            arrived("socket", number)
        case SocketEvent.Message(message):
            socket._messages.append(message.value)
            socket._serve()
        case SocketEvent.Closed(end):
            del _sockets[number]
            socket.code = end.code
            socket._over(end.reason)
            arrived("socket", number, error=ConnectionError(f"{socket.url}: {end.reason or 'it was closed'}"))
    return True


# So much may lie there that the plugin has not read.
_MOST = 4 << 20


class TcpLine(_Reader):
    """A TCP line. Whoever reads waits until enough has come, and gets None when the line is over
    before that. `async for words in line` goes through its lines of text."""

    def __init__(self, number: int, address: str, port: int):
        super().__init__()
        #: Who called, or the host that was called.
        self.address = address
        self.port = port
        self._number = number
        self._came = bytearray()

    def send(self, data: str | bytes) -> None:
        """At most 1 MiB at a time."""
        server.tcp_send(self._number, data)

    def close(self) -> None:
        """Hangs up once what was sent is out."""
        server.tcp_close(self._number)

    def _take(self, count: int) -> bytes:
        taken = bytes(self._came[:count])
        del self._came[:count]
        return taken

    async def read(self, count: int | None = None) -> bytes | None:
        """What has come by now, or as soon as something has; or so many bytes, once they are all there."""
        if count is None:
            return await self._want(lambda: self._take(len(self._came)) if self._came else None)
        return await self._want(lambda: self._take(count) if len(self._came) >= count else None)

    async def read_line(self) -> str | None:
        """The next line of text, without its end. (What came after the last end of a line, `read` gives.)"""

        def look():
            end = self._came.find(b"\n")
            return None if end < 0 else self._take(end + 1)[:end].removesuffix(b"\r").decode("utf-8", "replace")

        return await self._want(look)

    def __aiter__(self):
        return self

    async def __anext__(self):
        if (line := await self.read_line()) is None:
            raise StopAsyncIteration
        return line


_lines = {}
_ports = {}


class Tcp:
    """TCP lines, for protocols of a plugin's own."""

    async def connect(self, host: str, port: int, *, tls: bool = False) -> TcpLine:
        """Calls a service and waits until the line is through. A `ConnectionError` if it does not come about."""
        number = server.tcp_connect(host, port, tls)
        _lines[number] = TcpLine(number, host, port)
        await wait_for("tcp", number)
        return _lines.get(number) or TcpLine(number, host, port)

    def listen(self, port: int, called) -> None:
        """Listens on a port of the server's machine: `called` gets a `TcpLine` for everybody who calls."""
        if not callable(called):
            raise TypeError("tcp.listen takes a port and a function for whoever calls")
        server.tcp_listen(port)
        _ports[port] = called

    def stop_listening(self, port: int) -> None:
        server.tcp_stop_listening(port)
        _ports.pop(port, None)


tcp = Tcp()


def tcp_news(number: int, event):
    """What of the plugin's is to be called now, with what: True if nothing is, False if this is not a line of these."""
    if type(event) is TcpEvent.Caller:
        caller = event.value
        if caller.port not in _ports:
            return False
        line = _lines[number] = TcpLine(number, caller.address, caller.port)
        return _ports[caller.port], line
    line = _lines.get(number)
    if not line:
        return False
    match event:
        case TcpEvent.OPEN:
            arrived("tcp", number)
        case TcpEvent.Data(data):
            line._came += data
            line._serve()
            if len(line._came) > _MOST:
                line.close()
                del _lines[number]
                line._over(f"more than {_MOST >> 20} MiB came that the plugin did not read")
        case TcpEvent.Closed(why):
            del _lines[number]
            line._over(why)
            arrived("tcp", number, error=ConnectionError(f"{line.address}:{line.port}: {why or 'the line was closed'}"))
    return True
