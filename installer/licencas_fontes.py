"""Gera FONTES-LICENCAS.txt: o copyright que cada fonte declara (tabela `name`) e o texto da OFL 1.1.
Uso: python -I licencas_fontes.py <pasta com .ttf> <arquivo com o texto da OFL> <saida.txt>
"""
import pathlib
import struct
import sys


def nomes(caminho):
    b = caminho.read_bytes()
    tabelas = struct.unpack('>H', b[4:6])[0]
    for i in range(tabelas):
        tag, _, inicio, _ = struct.unpack('>4sIII', b[12 + 16 * i:28 + 16 * i])
        if tag == b'name':
            break
    else:
        return {}
    _, total, textos = struct.unpack('>HHH', b[inicio:inicio + 6])
    achados = {}
    for i in range(total):
        plataforma, _, _, nid, tam, pos = struct.unpack('>6H', b[inicio + 6 + 12 * i:inicio + 18 + 12 * i])
        cru = b[inicio + textos + pos:inicio + textos + pos + tam]
        if plataforma == 3 and nid in (0, 13):
            achados[nid] = cru.decode('utf-16-be', 'replace')
    return achados


pasta, ofl, saida = (pathlib.Path(a) for a in sys.argv[1:4])
texto = ofl.read_text(encoding='utf-8')
partes = ['Fontes distribuídas com o Eavely (vêm do Makepad). Cada uma segue a licença que declara abaixo.', '']
for fonte in sorted(pasta.glob('*.ttf')):
    n = nomes(fonte)
    if 0 not in n:
        sys.exit(f'{fonte.name}: sem copyright na fonte')
    # O Font Awesome Free não declara a licença no arquivo: as fontes dele são OFL 1.1 (fontawesome.com/license/free).
    licenca = n.get(13) or ('Font Awesome Free: SIL OFL 1.1 (https://fontawesome.com/license/free)' if fonte.name.startswith('fa-') else None)
    # Só a OFL é anexada: fonte com outra licença não pode ir no pacote sem o texto dela.
    if not licenca or not ('Open Font License' in licenca or 'SIL OFL' in licenca):
        sys.exit(f'{fonte.name}: licença que não é a OFL: {licenca}')
    partes += [fonte.name, '  ' + ' '.join(n[0].split()), '  ' + ' '.join(licenca.split()), '']
partes += [texto[texto.index('-' * 20):]]
saida.write_text('\n'.join(partes), encoding='utf-8')
