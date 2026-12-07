"""Build from canonical site sources; disposable staging stays in the OS temp directory."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from build_rust import build as build_rust
from export_rust_sources import export_sources


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--destination', required=True, type=Path)
    parser.add_argument('--hugo', default='hugo')
    parser.add_argument('--drafts', action='store_true')
    parser.add_argument('--model-samples', type=Path, help='下書きプレビューにだけローカル.cmeshを追加する')
    args = parser.parse_args()
    if args.model_samples and not args.drafts:
        parser.error('--model-samplesには--draftsが必要です')
    repository = Path(__file__).resolve().parents[1]
    destination = args.destination.resolve()
    if destination == Path(destination.anchor) or destination == repository or destination in repository.parents or repository in destination.parents:
        parser.error('Use a dedicated build destination outside the repository')
    compiler = repository / 'node_modules/typescript/bin/tsc'
    if not compiler.is_file():
        parser.error('TypeScript is missing; run npm ci at the repository root')
    # Canonical source is repository/site. This copy is temporary staging, never edited or committed.
    with tempfile.TemporaryDirectory(prefix='nagamushi-build-') as temporary:
        stage = Path(temporary) / 'site'
        shutil.copytree(repository / 'site', stage, ignore=shutil.ignore_patterns('public', 'resources', '.hugo_build.lock'))
        subprocess.run(['node', str(compiler), '--project', str(repository / 'tsconfig.json'),
                        '--outDir', str(stage / 'content')], cwd=repository, check=True)
        # 下書きのRust版は公開ビルドへ混入させない。公開時には生成を必須にする。
        for version in ('v04', 'v05', 'v06'):
            bundle = Path('content/lab/webgpu/experiments/rendering-sandbox') / version
            rust_page = repository / 'site' / bundle / 'index.md'
            if rust_page.exists() and (args.drafts or 'draft: true' not in rust_page.read_text(encoding='utf-8-sig')):
                export_sources(repository, stage / bundle, version)
                generated = build_rust(Path(temporary) / f'rust-web-{version}', version)
                for asset in ('sandbox.js', 'sandbox_bg.wasm'):
                    shutil.copy2(generated / asset, stage / bundle / asset)
        if args.model_samples:
            # 再配布未確認のモデルを正本や公開ビルドへ混入させない。
            asset_root = stage / 'static/models/clustered-mesh'
            catalog_path = asset_root / 'catalog.json'
            catalog = json.loads(catalog_path.read_text(encoding='utf-8'))
            for entry in catalog:
                if not entry['local_only']:
                    continue
                name = entry['file']
                if Path(name).name != name or '/' in name or '\\' in name:
                    raise ValueError('サンプル名はファイル名だけを指定してください')
                source = args.model_samples / name
                if source.is_file():
                    material_name = name[:-4] if name.endswith('.zst') else name
                    material_name = material_name[:-6] + '.cmeshmat' + ('.zst' if name.endswith('.zst') else '')
                    material = args.model_samples / material_name
                    if not material.is_file():
                        raise ValueError(f'材質ファイルがありません: {material}')
                    shutil.copy2(material, asset_root / material_name)
                    shutil.copy2(source, asset_root / name)
                    entry['available'] = True
                    entry['bytes'] = source.stat().st_size
            catalog_path.write_text(json.dumps(catalog, ensure_ascii=False), encoding='utf-8')
        command = [args.hugo, '--source', str(stage), '--destination', str(destination),
                   '--cacheDir', str(Path(temporary) / 'cache'), '--noBuildLock',
                   '--cleanDestinationDir', '--minify', '--panicOnWarning']
        if args.drafts:
            command.append('--buildDrafts')
        subprocess.run(command, cwd=repository, check=True)
        if not args.drafts:
            subprocess.run([sys.executable, str(repository / 'tools/validate_site.py'),
                            str(destination)], cwd=repository, check=True)
    print(f'Built site: {destination}')


if __name__ == '__main__':
    main()
