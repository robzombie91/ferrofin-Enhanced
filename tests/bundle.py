from pathlib import Path
def bundle(file):
    js = Path('web', file).read_text()
    for name in ('random', 'settings', 'features'):
        js = js.replace('/* '+name.upper()+' */',Path('web',name+'.js').read_text())
    return js.replace('__SCHEMA__',Path('web/settings.json').read_text()).replace('__GUID__','test')

if __name__ == '__main__':
    import sys
    dashboard = '--dashboard' in sys.argv
    print(Path('tests/dashboard.js' if dashboard else 'tests/browser.js').read_text())
    print(bundle('config.html').split('<script type="text/javascript">')[1].split('</script>')[0]
          if dashboard else bundle('main.js'))
    print('test().catch(e=>{console.error(e);process.exitCode=1})')
