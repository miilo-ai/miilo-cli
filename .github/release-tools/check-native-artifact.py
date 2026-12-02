"""Exercise the exact native archive before its publishing job can start."""
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
import zipfile
from version import read_version
from archive_paths import validate_zip_members

root = Path.cwd()
for target in os.environ['TARGETS'].split(','):
    archives = [p for p in (root/'target/distrib').glob('*'+target+'*') if p.name.endswith(('.tar.xz','.tar.gz','.zip'))]
    if len(archives) != 1:raise RuntimeError('Expected exactly one native archive per target')
    with tempfile.TemporaryDirectory(prefix='miilo-installed-') as folder:
        stage=Path(folder)
        if archives[0].suffix=='.zip':
            with zipfile.ZipFile(archives[0]) as archive:
                validate_zip_members(stage, archive.namelist())
                archive.extractall(stage)
        else:
            with tarfile.open(archives[0]) as archive:archive.extractall(stage,filter='data')
        name='miilo-ce' if (root/'crates/server').exists() else 'miilo'
        binaries=[p for p in stage.rglob(name+('.exe' if os.name=='nt' else '')) if p.is_file()]
        if len(binaries)!=1:raise RuntimeError('Native archive has no unique executable')
        binary=binaries[0]
        reported = subprocess.check_output([str(binary),'--version'],text=True,timeout=15).strip()
        if reported.split()[-1] != read_version(root):raise RuntimeError('Installed binary version differs from release manifests')
        if not list(stage.rglob('LICENSE')):raise RuntimeError('Native archive is missing LICENSE')
        print(reported)
        env=dict(os.environ)
        for key in ['MIILO_TOKEN','MIILO_TOKEN_FILE','MIILO_CE_TOKEN','MIILO_CE_TOKEN_FILE']:env.pop(key,None)
        if name=='miilo-ce':
            env.update(MIILO_CE_BINARY=str(binary),MIILO_CREDENTIAL_CLI_CHECK='0')
            subprocess.run([sys.executable,'scripts/test-credential-lifecycle.py'],env=env,check=True,timeout=30)
        else:
            local_binaries=[p for p in stage.rglob('miilo-local'+('.exe' if os.name=='nt' else '')) if p.is_file()]
            if len(local_binaries)!=1:raise RuntimeError('Native CLI archive must include miilo-local')
            local_version=subprocess.check_output([str(local_binaries[0]),'--version'],text=True,timeout=15).strip()
            if local_version.split()[-1]!=read_version(root):raise RuntimeError('Local engine archive version mismatch')
            # Probe the extracted payload, never target/debug or a sibling checkout.
            # Local manual state has no source accounts or executor configured.
            env.update(MIILO_HOME=str(stage/'home'),
                       XDG_CONFIG_HOME=str(stage/'config'),
                       XDG_STATE_HOME=str(stage/'state'))
            for key in ['GH_TOKEN', 'GITHUB_TOKEN']:
                env.pop(key, None)
            submission=stage/'submission.json'
            submission.write_text(json.dumps({
                'id':'release-probe', 'revision':'one', 'workflowId':'probe',
                'title':'Synthetic release probe', 'summary':'No external executor'}))
            def inbox(*args):
                result=subprocess.run([str(binary),'--json','inbox','--state',
                    str(stage/'inbox'),*args],env=env,capture_output=True,
                    text=True,timeout=15,check=True)
                return json.loads(result.stdout)
            if os.name=='nt':
                help_text=subprocess.check_output([str(binary),'inbox','--help'],
                    env=env,text=True,timeout=15)
                if not all(command in help_text for command in ['import','list','decide','serve']):
                    raise RuntimeError('Installed Windows archive lacks Inbox commands')
                refused=subprocess.run([str(binary),'inbox','--state',str(stage/'inbox'),
                    'import',str(submission)],env=env,capture_output=True,text=True,timeout=15)
                if refused.returncode==0 or 'requires Unix permission semantics' not in refused.stderr+refused.stdout:
                    raise RuntimeError('Windows private local Inbox did not fail closed as documented')
                if (stage/'inbox').exists():raise RuntimeError('Windows created unsupported local Inbox state')
                print('Windows Inbox command surface and private-store refusal passed; remote HTTPS intake is supported')
            else:
                inbox('import',str(submission))
                items=inbox('list')['items']
                if len(items)!=1:raise RuntimeError('Installed Inbox import/list failed')
                item=items[0]
                result=inbox('decide',item['providerId']+'/'+item['id'],
                    '--action','accept','--revision',item['revision'],
                    '--request-id','release-probe', '--confirmed-at',
                    datetime.now(timezone.utc).isoformat())
                if result['status']!='completed':raise RuntimeError('Installed Inbox decision failed')
                if inbox('list')['items'][0]['extensions']['io.miilo.intake']['decision']!='accepted':
                    raise RuntimeError('Installed Inbox acceptance was not persisted')
                print('Extracted archive Inbox import/list/accept passed')
            env['MIILO_MOCK_PORT']='38765'
            server=subprocess.Popen([sys.executable,'scripts/mock_api.py'],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
            try:
                endpoint='http://127.0.0.1:38765'
                for _ in range(50):
                    try:
                        request=urllib.request.Request(endpoint+'/health',headers={'Authorization':'Bearer smoke-token'})
                        urllib.request.urlopen(request,timeout=1).close();break
                    except OSError:time.sleep(.1)
                else:raise RuntimeError('Fixture API failed to start')
                token=stage/'token';token.write_text('smoke-token\n');token.chmod(0o600)
                result=subprocess.run([str(binary),'--endpoint',endpoint,'--token-file',str(token),'--json','doctor'],env=env,capture_output=True,text=True,timeout=15,check=True)
                assert json.loads(result.stdout)['health']['ok'] is True
                assert 'smoke-token' not in result.stdout+result.stderr
                if os.name!='nt' and os.environ.get('MIILO_OWL_BINARY'):
                    env['MIILO_LOCAL_BINARY']=str(local_binaries[0])
                    subprocess.run([sys.executable,'scripts/test-local-widget.py'],env=env,check=True,timeout=30)
            finally:
                server.terminate();server.wait(timeout=5)
        print('Installed archive accepted:',archives[0].name)
