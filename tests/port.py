"""Generate the client adapter tests from the actual packed runtime assets."""
import subprocess
import tempfile
from pathlib import Path
import json, re
with tempfile.TemporaryDirectory() as temp:
    root=Path(temp)
    subprocess.run(['python3','-B','port/assets.py',temp,'--dump'],check=True)
    html=(root/'@Jellyfin Enhanced').read_text()
    assert len(re.findall(r'<button[^>]+data-tab=',html))==14
    assert (root/'Configuration/jeAdmin.css').stat().st_size>30000
    assert ' : isAdministrator()' not in (root/'js/tags/tag-item-editor.js').read_text()
    assert "id: 'item-looks'" not in (root/'js/enhanced/admintags/sections/rules.js').read_text()
    assert '/admin/configuration' not in (root/'js/core/tag-look.js').read_text()
    assert 'TagLookItemOverrides' not in json.loads(Path('public-fields.json').read_text())
    for js in root.rglob('*.js'):
        print('new Function('+json.dumps(js.read_text())+');')
    for page in root.glob('@*'):
        for snippet in re.findall(r'<script[^>]*>(.*?)</script>',page.read_text(),re.S):
            print('new Function('+json.dumps(snippet)+');')
    print(Path('tests/visibility.js').read_text().replace('/* PACKED_EVENTS */',(root/'js/enhanced/events.js').read_text()))
    page=(root/'Configuration/page.js').read_text()
    key=page[page.rindex("JEAdmin.onDocument('click', async event => {"):page.rindex('})();')]
    plugin=(root/'js/plugin.js').read_text()
    i=plugin.index('JE.ferrofinLibrary =')
    native=plugin[i:plugin.index('})();',i)+5]
    print(Path('tests/native.js').read_text().replace('/* NATIVE */',native).replace('/* KEY */',key))
    print(Path('tests/integration.js').read_text())
    bridge=(root/'Configuration/jeAdmin.js').read_text()
    print(bridge[bridge.index('window.ferrofinEnhancedPatch ='):])
    print(Path('port/library.js').read_text())
    print('integration().catch(e=>{console.error(e);process.exitCode=1})')
    page=(root/'Configuration/page.js').read_text()
    handler=page[page.index('async function testTmdbConnection('):page.index('// Plugin detection state.')]
    print(Path('tests/tmdb-button.js').read_text().replace('/* HANDLER */',handler))
    print('testButton().catch(e=>{console.error(e);process.exitCode=1})')
