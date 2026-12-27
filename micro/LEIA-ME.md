# NitroView Micro

Versão experimental independente em C para Linux x86-64, com /proc e tela X11 ou XWayland de 24 bits. O executável estático funciona sozinho. Abra pelo terminal com `./nitroview foto.jpg` ou `./nitroview ~/Imagens`. Aceita vários caminhos. Não usa seletor de arquivo. Para registrar a opção “Abrir com” sem substituir o NitroView, rode `sh instalar.sh`.

Use n/p ou cliques esquerdo/direito para navegar, +/− ou roda para zoom, 1 para tamanho real, 0 para ajustar, setas para deslocar, r para girar e q ou Esc para fechar.

## Consumo e limites

O processo verifica o tamanho inicial em /proc/self/statm e aplica RLIMIT_AS de 1.020 KiB ao entrar em main. O limite abrange código, pilha e alocações virtuais do visualizador. Não limita a inicialização pelo sistema antes de main, o servidor X, o compositor, o cache de arquivos do Linux nem a memória gráfica. O programa não inicia processos auxiliares.

No Debian 13, em janela de 900 × 650, amostras do RSS em /proc/PID/smaps_rollup durante abertura de um degradê PNG Full HD, troca para JPEG sequencial 6000 × 4000, zoom de 100%, deslocamento, rotação e retorno ao PNG ficaram em 580–596 KiB após a renderização. Maior amostra de RSS de 768 KiB. VmPeak de 1.008 KiB em /proc/PID/status. Esses números variam conforme a entrada e o ambiente.

Compatível com PNG sem entrelaçamento e JPEG sequencial em tons de cinza ou RGB/YCbCr. Largura máxima de 8192 pixels, janela até 8192 por eixo. Imagens com metadados grandes, pastas extensas ou arquivos que exijam mais memória podem falhar ou fechar o programa. JPEG progressivo, PNG Adam7 e outros formatos ficam de fora. Cada redesenho relê o arquivo por linhas. A escala por vizinho mais próximo pode perder detalhes. O limite é específico deste binário. Uma recompilação maior pode não caber nele.

## Compilação

Para recompilar com musl, use Alpine Linux 3.22 x86-64 com build-base, libxcb-dev, libxcb-static, libxdmcp-dev, xorgproto, libpng-dev, libpng-static, zlib-dev e zlib-static. Extraia https://www.ijg.org/files/jpegsrc.v9f.tar.gz e https://www.x.org/releases/individual/lib/libXau-1.0.12.tar.xz nesta pasta e rode sh build.sh. O binário distribuído foi compilado no Debian com GCC configurado para musl e bibliotecas estáticas do Alpine. A compilação nativa no Alpine não foi testada.

This software is based in part on the work of the Independent JPEG Group. Consulte licencas/ para os avisos das bibliotecas.

Esta versão agrupa linhas antes de enviá-las ao X11. Em sete aberturas por arquivo após aquecimento, as medianas até detectar pixels perto da borda inferior foram 73 ms para JPEG Full HD, 125 ms para PNG Full HD e 134 ms para JPEG de 24 MP. Testes com degradês sintéticos em cache.
