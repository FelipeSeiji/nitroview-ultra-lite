# NitroView Ultra Lite 0.2.2

As instruções de compilação abaixo valem para a branch principal. Os pacotes de versões anteriores podem conter auxiliares antigos.

## Renderização adaptativa em v0.2.2

O visualizador dimensiona os buffers de decodificação pela largura real da imagem e os libera após o uso. Imagens PNG RGB e RGBA de 8 bits compatíveis evitam conversões intermediárias.

## Decodificação nativa

Compile a partir da raiz do repositório. O auxiliar em Rust atende aos dois nomes. Para formatos adicionais, instale ImageMagick com o comando convert e o utilitário timeout.

```sh
cargo build --locked --release
CARGO_ENCODED_RUSTFLAGS='' cargo build --locked --release --manifest-path extras/Cargo.toml
install -Dm755 target/release/nitroview "$HOME/.local/bin/nitroview"
install -Dm755 extras/target/release/nitroview-codecs "$HOME/.local/bin/nitroview-codecs"
ln -sfn nitroview-codecs "$HOME/.local/bin/nitroview-plus"
```

O decodificador usa arquivos temporários anônimos para entregar linhas RGBA ao leitor. Abre o primeiro quadro de GIF, WebP estático e JPEG progressivo sem EXIF. Usa o seletor nitro-dialog do NitroArch quando instalado. Mantenha nitroview-plus para os formatos restantes, pastas e casos de compatibilidade. O limite do processo de visualização não se aplica ao pico durante a decodificação nem ao espaço temporário.


## Janela principal

O programa identifica PNG e JPEG comuns e abre esses arquivos diretamente. Instale nitroview-plus para o seletor de arquivos e a conversão automática dos demais formatos. Imagens convertidas usam arquivos temporários anônimos. A meta de memória do visualizador não abrange o pico da conversão externa.

Os executáveis desta versão incluem os atalhos descritos acima.


## Auxiliar em Rust

Abra com `nitroview-plus imagem.webp` ou use o seletor do KDialog sem argumentos. Instale ImageMagick e o leitor em `~/.local/bin/nitroview`. O complemento prepara imagens incompatíveis antes de iniciar o binário nativo. Requer Linux com `/proc`. Mostra apenas o primeiro quadro de GIF e a primeira página de TIFF. Até 256 conversões simultâneas. O processamento temporário usa RAM e espaço em disco adicionais. As limitações abaixo descrevem o leitor nativo.

Depois de instalar o programa principal, execute na raiz do repositório:

```sh
install -Dm755 extras/target/release/nitroview-codecs "$HOME/.local/bin/nitroview-plus"
```


Visualizador experimental para Linux x86-64 com X11 ou XWayland local, tela padrão de 24 bits e ordem de bytes little-endian. O leitor principal é escrito em Rust. O executável estático usa no_std, chamadas diretas ao Linux e protocolo X11. O Rust inclui assembly inline para a entrada do processo, chamadas ao kernel e operações de memória. A convenção de chamada extern "C" identifica a ABI de símbolos implementados em Rust. A compilação não usa fontes C, libc, Xlib, libjpeg ou libpng.

## Uso

Baixe o [pacote para Linux](https://github.com/FelipeSeiji/nitroview-ultra-lite/releases/download/v0.2.2/nitroview-0.2.2-linux-x86_64.tar.gz), extraia e abra o terminal na pasta extraída.

```sh
./nitroview foto.jpg
./nitroview imagem.png foto.jpg
./nitroview ~/Imagens
```

Para instalar sem sudo, execute `install -Dm755 nitroview "$HOME/.local/bin/nitroview"`. Para compilar, use `cargo build --release --locked` na raiz com a pasta .cargo presente. O binário sai em target/release/nitroview. Testado com Rust 1.101.0 no Debian 13.

| Teclas | Ação |
|---|---|
| n, espaço ou clique esquerdo | Avançar |
| p, Backspace ou clique direito | Voltar |
| +, − ou roda | Zoom |
| 0 ou 1 | Ajustar ou exibir em tamanho real |
| Setas | Deslocar |
| r | Girar 90 graus |
| q ou Esc | Sair |

## Compatibilidade

Suporta JPEG baseline e PNG sem entrelaçamento. A versão 0.2.0 deixa de usar o fallback da Imlib2 e o seletor KDialog. JPEG progressivo, PNG Adam7, WebP, GIF e outros formatos não são suportados. Use caminhos explícitos ou pastas sem recursão. A lista aceita até 2.048 caminhos e 65.535 bytes de nomes completos. Largura máxima de 8.192 pixels, altura de 65.000 e janela até 8.000 por eixo. Não há cache de fotos. Cada redesenho relê o arquivo. Use imagens confiáveis. O leitor PNG não valida todos os CRCs e arquivos inválidos podem encerrar o programa.

## Medições locais

Executável de 75.784 bytes. Em janela de 900 × 650, o RSS amostrado em /proc/PID/smaps_rollup foi de 492 KiB ao abrir um PNG Full HD e chegou a 672 KiB durante navegação, zoom e rotação com um JPEG de 24 MP. O processo aplica RLIMIT_AS de 1.020 KiB após iniciar. O limite não inclui o servidor gráfico, compositor ou cache do Linux e pode causar falhas com entradas grandes.

Medianas de três aberturas de degradês em cache, até detectar pixels próximos à borda inferior da imagem via X11. PNG Full HD em 107 ms, JPEG Full HD em 126 ms e JPEG 6000 × 4000 em 699 ms. O JPEG de 24 MP ficou mais lento que na variante anterior. Os resultados variam por arquivo e sistema.

As dependências estão fixadas em Cargo.lock. Consulte a pasta licenses para avisos de terceiros.
