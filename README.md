# NitroView Ultra Lite

Visualizador de imagens em Rust inspirado no NSXIV. Extraia o ZIP e execute `./instalar.sh` sem sudo para adicionar ao menu. Com o código-fonte, execute `./build.sh` antes. O menu usa KDialog sob demanda para escolher um arquivo. Com argumentos, o programa dispensa KDialog.

`./nitroview foto.jpg` ou `./nitroview ~/Imagens`

## Requisitos e uso

Visualizador para Linux com X11 ou XWayland. Requer libX11.so.6 e libImlib2.so.1 (no Debian 13, libx11-6 e libimlib2t64). Para compilar com Rust estável e GCC, execute `cargo build --release --locked` nesta pasta e depois `./target/release/nitroview ~/Imagens`. Aceita também vários arquivos. Pastas são lidas sem recursão.

- n, espaço ou clique esquerdo avançam. p, Backspace ou clique direito voltam.
- +, - ou roda ajustam o zoom. 0 ajusta à janela sem ampliar. 1 mostra tamanho real.
- Setas deslocam. r gira 90 graus sem alterar o arquivo. q ou Esc fecha.

## Prévia de baixo consumo

PNGs são lidos por linhas com média de cores ponderada pela opacidade. Nos PNGs entrelaçados, as sete passagens Adam7 contribuem para a prévia reduzida. JPEGs YCbCr sequenciais e progressivos usam a escala da libjpeg-turbo. A redução entra em ação quando pelo menos uma dimensão é o dobro da área disponível. Use extensões .png, .jpg ou .jpeg.

A prévia pode diferir levemente em nitidez. O zoom lê o original do disco quando necessário. Pressione 0 para voltar à prévia e liberar a imagem integral. Durante a troca, as duas versões podem coexistir brevemente. JPEGs progressivos também precisam de memória temporária para os coeficientes. Outros formatos usam a Imlib2 em resolução integral. Sem reprodução de animações.

Para compilar o módulo auxiliar src/preview.c no Debian, instale libjpeg62-turbo-dev e libpng-dev. O executável requer libjpeg.so.62, libpng16.so.16 e liblz4.so.1 (liblz4-1 no Debian) além da Imlib2 e da X11.

## Memória durante o zoom

Nos arquivos com prévia reduzida, o NitroView usa a prévia enquanto houver resolução suficiente. Para mostrar mais detalhes, lê um recorte da região visível com cerca de 128 pixels de margem na tela. Abaixo de 100%, reduz também o recorte em fatores de 2, 4 ou 8 quando possível. Acima de 100%, amplia os pixels da região original. A tecla 1 seleciona o tamanho real e 0 volta ao ajuste automático.

O programa relê o arquivo ao mudar a escala ou sair da margem com as setas. Isso pode causar pausas. Escalas fracionárias podem ter pequenas diferenças de interpolação. Em arquivos sem prévia reduzida ou se o recorte falhar, a Imlib2 pode carregar a imagem inteira.

Em JPEGs progressivos compatíveis, a libjpeg usa uma janela de linhas de coeficientes. As demais linhas ficam comprimidas sem perdas com LZ4 em RAM. Não há arquivos temporários. A economia varia com o conteúdo. Essa estratégia aumenta o uso de CPU durante a decodificação.

## Medições anteriores da compressão de JPEGs

Janela de 900 × 650, Linux x86-64, valores de VmRSS e VmHWM do processo em /proc. As medições não incluem a memória do servidor X. Cada comparação usa o mesmo arquivo nas duas versões.

| Pico na abertura de JPEG progressivo | Antes | Depois |
|---|---:|---:|
| Degradê de 6000 × 4000 | 78,3 MiB | 12,6 MiB |
| Textura de 3200 pixels de largura | 56,0 MiB | 20,5 MiB |

No degradê, a memória residente após a renderização foi de 17,1 MiB a 80%, 20,6 MiB a 64%, 26,1 MiB a 51,2% e 13,4 MiB a 125%. Em escalas próximas de 50%, o recorte pode precisar de mais pixels que em 100%. O tempo de CPU na abertura do degradê passou de cerca de 0,2 s para 0,4 s nesta execução.

## Navegação e tamanho do executável

O executável Linux x86-64 passou de 476.120 para 365.456 bytes. O script build.sh usa o modo de otimização de tamanho do Cargo e remove os cabeçalhos de seção quando o strip oferece essa opção. A interface liga diretamente as funções usadas da libX11. O processamento de PNGs opacos evita gerar um canal alfa para cada linha lida.

Ao receber comandos consecutivos de navegação já enfileirados, o visualizador calcula o destino e decodifica apenas o arquivo final do grupo. Não há pré-carregamento de fotos. Teclas que mantêm a imagem na mesma posição e escala evitam trabalho repetido.

Medianas de três execuções por versão em janela de 900 × 650. A CPU é o tempo acumulado do processo durante a sequência, sem a abertura inicial. RSS é o maior valor observado após as ações. O pico inclui alocações temporárias desde a abertura (VmHWM). Valores de memória em MiB.

| Sequência | CPU anterior → atual (ms) | RSS anterior → atual | Pico anterior → atual |
|---|---:|---:|---:|
| Seis trocas individuais | 1.288 → 1.183 | 10,92 → 10,87 | 32,92 → 32,97 |
| Treze comandos em três grupos | 3.222 → 566 | 33,87 → 10,80 | 35,42 → 12,34 |
| Zoom com repetição de 100% | 924 → 658 | 20,25 → 20,19 | 23,71 → 23,80 |

A sequência individual foi nnnnnp. Os grupos foram nnnnn, pppp e nnnp. Para o zoom, as teclas foram 11--10. A lista incluiu um PNG pequeno, PNG comum e entrelaçado, JPEG progressivo e sequencial de 24 MP e JPEG Full HD. A economia varia conforme a imagem e o ritmo dos comandos.
