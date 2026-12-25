"""Run the three client suites with JavaScriptCore on hosts without Node."""
import ctypes as c
import subprocess
import sys
from pathlib import Path

lib = c.CDLL('libjavascriptcoregtk-6.0.so.1')
P = c.c_void_p


def bind(name, result, *args):
    fn = getattr(lib, name)
    fn.argtypes, fn.restype = args, result
    return fn


def evaluate(ctx, source):
    err = P()
    script = bind('JSStringCreateWithUTF8CString', P, c.c_char_p)(source.encode())
    val = bind('JSEvaluateScript', P, P, P, P, P, c.c_int, P)(ctx, script, None, None, 1, c.byref(err))
    text = bind('JSValueToStringCopy', P, P, P, P)(ctx, err.value or val, None)
    buf = c.create_string_buffer(4096)
    bind('JSStringGetUTF8CString', c.c_size_t, P, P, c.c_size_t)(text, buf, len(buf))
    if err.value:
        raise RuntimeError(buf.value.decode())
    return buf.value.decode()


for name, args, functions in [
    ('browser', ['bundle.py'], ['test']),
    ('dashboard', ['bundle.py', '--dashboard'], ['test']),
    ('packed client', ['port.py'], ['integration', 'testButton', 'previewTest']),
]:
    ctx = bind('JSGlobalContextCreate', P, P)(None)
    script = subprocess.check_output([sys.executable, '-B', str(Path('tests') / args[0]), *args[1:]], text=True)
    for fn in functions:
        call = fn + '().catch'
        assert script.count(call) == 1
        script = script.replace(call, fn + '().then(()=>globalThis.passed++).catch')
    evaluate(ctx, 'var process={},passed=0,console={error:e=>globalThis.failure=String(e)};' + script)
    result = evaluate(ctx, 'globalThis.failure || passed')
    if result != str(len(functions)):
        raise RuntimeError(f'{name} completed with {result}')
    bind('JSGlobalContextRelease', None, P)(ctx)
    print(name, 'passed')
