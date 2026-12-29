# PZ Mod Manager

[English](README.md) | Español

Gestor de mods para Project Zomboid (Build 42) en Windows y Linux. Cada perfil tiene su lista de mods, su orden de carga y su propia carpeta de partidas y opciones, y al jugar la app arranca el juego con ese perfil. También instala y actualiza ZombieBuddy para usar mods Java.

La interfaz está en español y en inglés.

![Ordenar la carga: cada movimiento dice por qué](screenshots/sort.gif)

## Descarga

Descarga el instalador desde [Releases](https://github.com/Ledezma28-1/pz-mod-launcher/releases/latest). La app también tiene [página en el Workshop de Steam](https://steamcommunity.com/sharedfiles/filedetails/?id=3851172125); suscribirse no añade nada al juego.

Cada instalador lo compila [GitHub Actions](.github/workflows/release.yml) a partir del código etiquetado de este repositorio, no el PC de nadie. Las notas de la versión traen su SHA-256, y GitHub firma un registro de dónde se compiló, que puedes comprobar con [GitHub CLI](https://cli.github.com):

```bash
gh attestation verify PZ.Mod.Manager_<versión>_x64-setup.exe --repo Ledezma28-1/pz-mod-launcher
```

**Linux:** la misma versión trae un AppImage y un `.deb` para Linux de 64 bits. Dale permiso de ejecución al AppImage y ábrelo, o instala el `.deb` con `sudo apt install ./PZ.Mod.Manager_<versión>_amd64.deb`. La app usa `curl` o `wget` para la red, y `zenity` o `kdialog` para elegir archivos; los escritorios suelen traerlos. El AppImage se actualiza solo desde la app; el `.deb` te avisa de la versión nueva y la instalas igual que la primera vez. Hay cosas que todavía no se han probado en un Linux real, y la app las enumera en Ajustes › Versión. Se agradece cualquier aviso de lo que funcione o falle.

## En acción

| | |
|---|---|
| ![Desactivar un mod que no cargará quita su conflicto](screenshots/conflicts.gif) | ![Añadir mods instalados a un perfil desde la Biblioteca](screenshots/library.gif) |
| Arreglar un conflicto desde la lista. | Añadir mods instalados a un perfil. |
| ![Errores de la consola del juego agrupados por mod](screenshots/console.gif) | |
| Leer los errores del juego, agrupados por mod. | |

## Capturas

| | |
|---|---|
| ![Inicio: perfiles y mods destacados de la semana](screenshots/home.png) | ![Conflictos agrupados por tema, con el arreglo del seleccionado](screenshots/conflicts.png) |
| Inicio: tus perfiles y los mods destacados de la semana | Conflictos, agrupados por tema |
| ![Errores de la consola del juego agrupados por mod](screenshots/console.png) | ![Biblioteca de mods instalados, lista para añadirlos a un perfil](screenshots/library.png) |
| Errores de la consola del juego, agrupados por mod | Biblioteca: todos los mods instalados, listos para añadir a un perfil |
| ![Mapas de un perfil, con las celdas donde se pisan dos](screenshots/maps.png) | ![Partidas y las copias que se guardan de cada una](screenshots/saves.png) |
| Mapas del perfil y dónde se pisan | Partidas, con las copias de cada una |

Los GIF y las capturas usan datos de ejemplo y están en inglés.

## Qué hace

- Perfiles aislados: cada uno usa su carpeta con `-cachedir`, así que las partidas, las opciones y la lista de mods de un perfil no se mezclan con las de otro ni con las del juego. Si añades mods a un perfil, también puede añadirlos a sus partidas ya creadas.
- Orden de carga calculado con las mismas reglas que lee el juego (`require`, `loadModAfter`, `loadModBefore`), con orden automático y orden manual. La lista se puede dividir en secciones con nombre (plegar, arrastrar, ordenar una sección sola); el juego sigue recibiendo una lista normal.
- Detección de conflictos: requisitos que faltan, mods de otra versión del juego o de Build 41, mods incompatibles, IDs repetidos, ciclos de requisitos, archivos que un mod pisa a otro, funciones Lua que se anulan entre mods y parches Java que tocan los mismos métodos.
- Mapa de cada perfil: el mapa del juego con los mods de mapas encima, las celdas donde dos mods de mapas ocupan las mismas casillas y una vista previa de los mapas instalados antes de activarlos.
- ZombieBuddy: lo instala, lo actualiza y lo desinstala, con copia de seguridad de lo que cambia en la carpeta del juego.
- Workshop dentro de la app: buscar mods y colecciones, suscribirse y añadirlos a un perfil. Un mod puede traer también sus requisitos.
- Consola del juego en vivo, resumen de por qué falló una partida y búsqueda por mitades del mod que la rompe.
- Editor de opciones de servidor y de sandbox, y las líneas `Mods=`, `WorkshopItems=` y `Map=` listas para copiar en un `.ini`.
- Compartir un perfil en un archivo `.pzprofile` e importarlo en otro PC.
- Un perfil a partir del `.ini` de un servidor: sus mods, su orden y sus mapas, con la opción de suscribirte a los elementos del Workshop que te falten.
- Copias de tus partidas de un jugador: al cerrar el juego, la app copia la partida que has jugado con su lista de mods. Recuperar una copia crea una partida nueva y nunca sobrescribe ninguna.
- Un medidor de rendimiento: elige uno en los ajustes del perfil (Lua, o Java con ZombieBuddy) y la pestaña Rendimiento muestra cuántos milisegundos tarda el Lua de cada mod mientras juegas, un gráfico de los frames lentos y qué los causó, y una comparación entre dos partidas.
- Actualizaciones: la app descarga la versión nueva y la instala cuando la cierras, o pregunta antes, o solo avisa (Ajustes › Versión). Después de actualizar muestra qué cambió en cada versión que te saltaste.

## Qué toca en tu PC

La app necesita hacer cosas que pueden llamar la atención en un antivirus o en una revisión de código. Esto es todo lo que hace fuera de su propia carpeta:

- Carpeta del juego: solo la cambia cuando instalas, actualizas o desinstalas ZombieBuddy desde la app. Antes guarda una copia de cada archivo con su SHA-256 para poder restaurarlo. Instalar copia ahí `ZombieBuddy.jar` y `zbNative.dll`. La app no edita `ProjectZomboid64.json` ni `ProjectZomboid64.bat`: pasa `-agentlib:zbNative` en la línea de arranque de cada perfil que usa mods Java. Al desinstalar, también quita `-agentlib:zbNative` de esos dos archivos si lo puso el instalador oficial de ZombieBuddy.
- Steam: para el Workshop carga el `steam_api64.dll` que trae el juego y se identifica como Project Zomboid (App ID 108600). Mientras tienes abierta la pantalla del Workshop, y también al entrar en Inicio, cuando se renuevan los destacados, Steam te muestra jugando a Project Zomboid. La sesión se cierra antes de lanzar el juego.
- Datos de Steam: lee, sin modificarlos, `loginusers.vdf`, `localconfig.vdf` y la caché de avatares para mostrar tu nombre, tu foto y tus horas de juego. También lee el registro de Windows para encontrar dónde está instalado Steam.
- Archivos propios: los perfiles van en `%USERPROFILE%\PZModManager\perfiles` y los ajustes, cachés y registros en `%APPDATA%\PZModManager`.
- En Linux: los perfiles van en `~/PZModManager/perfiles` y los ajustes y registros en `~/.config/PZModManager`. ZombieBuddy es solo `ZombieBuddy.jar`, cargado con `-javaagent` en vez de `-agentlib:zbNative`, y el Workshop usa la `natives/libsteam_api.so` del juego. Steam se busca en `~/.steam`, `~/.local/share/Steam` o su carpeta de Flatpak, no en el registro.
- Partidas: al cerrar el juego lee la partida de un jugador que has jugado, también en la carpeta `Zomboid/Saves` del propio juego, y guarda las cinco últimas copias en `PZModManager/copias-partidas`, dentro de tu carpeta de usuario. Recuperar una copia crea siempre una partida nueva, y en la carpeta del propio juego pregunta antes. Las copias se pueden apagar en Ajustes. En las partidas de un perfil también cambia la lista de mods (`mods.txt`): cuando le pides añadirles mods y al encender o apagar el medidor de rendimiento.
- Mods locales: desinstalar un mod que no es del Workshop manda su carpeta a la Papelera.
- Compartir un perfil: el archivo `.pzprofile` se guarda en tu carpeta de Descargas.
- Contraseñas de servidor: al editar las opciones de un servidor, sus contraseñas se escriben solo en el `.ini` de ese servidor, donde el juego las necesita. Al importar el `.ini` de un servidor lee sus mods, sus elementos del Workshop, sus mapas y su nombre, y no guarda nada más.
- Medidor de rendimiento: solo en el perfil donde lo actives. Pone un mod pequeño de Lua, o con ZombieBuddy un mod Java que ZombieBuddy te pide aprobar, en la carpeta propia de ese perfil y el primero de su lista, y guarda ahí la grabación de Java. Nada va a la carpeta del juego, y al apagarlo se quita.
- Red: habla con Steam (a través del cliente de Steam abierto) y descarga las imágenes de las fichas del Workshop desde donde estén alojadas. Un minuto después de abrirse y una vez al día pregunta a las versiones de este repositorio en GitHub si hay una nueva; también las lee justo después de actualizarse, para enseñar qué cambió. Según Ajustes › Versión, descarga el instalador nuevo, comprueba su firma con una clave que lleva la app y lo instala cuando la cierras; nunca instala con el juego abierto. La búsqueda se puede desactivar. No tiene telemetría ni servidores propios.

El instalador no está firmado con un certificado de Windows, así que SmartScreen avisará de que el editor es desconocido.

## Requisitos

- Windows 11 (no está probada en otras versiones), o Linux de 64 bits con Steam (probada en Ubuntu dentro de WSL; la app enumera lo que falta por probar en Ajustes › Versión).
- Project Zomboid Build 42 instalado desde Steam.

## Compilar

Hacen falta [Rust](https://rustup.rs) estable y las herramientas de compilación de C++ de Visual Studio. El instalador necesita además Node.js, para la herramienta que lo empaqueta, y un JDK 25 para compilar el medidor de rendimiento de Java: ejecuta antes `sh meter/build.sh` una vez.

```bash
cd native
cargo run --release
```

`cargo run --release --features demo -- --demo` la abre con datos de ejemplo, sin el juego. Para probar el medidor de Java sin el instalador, copia `meter/out/*.jar` en `native/target/release/meter/`.

Para generar el instalador, desde la carpeta del repositorio:

```bash
npm ci
sh native/tools/pack.sh
```

El instalador queda en `native/target/release/bundle/nsis/`. La línea de comandos de Tauri solo lo empaqueta: la app no usa Tauri ni WebView.

En Linux también hacen falta `libfontconfig1-dev libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev` (nombres de Ubuntu) y, en `~/.cache/tauri`, las dos herramientas de AppImage que descarga el [workflow de publicación](.github/workflows/release.yml). Los paquetes quedan en `native/target/release/bundle/appimage/` y `native/target/release/bundle/deb/`.

`native/vendor` contiene dos crates de Slint 1.19.1 modificados; los cambios están en `native/slint.patch`. Los textos de la interfaz están en `native/texts`.

## Créditos

ZombieBuddy es de [zed-0xff](https://github.com/zed-0xff/ZombieBuddy). Este proyecto no tiene relación con The Indie Stone ni con el autor de ZombieBuddy.

Si la app te resulta útil, puedes [invitarme a un café](https://buymeacoffee.com/ledezzma).

## Licencia

MIT, ver [LICENSE](LICENSE), salvo:

- `native/vendor`: código de Slint, con sus propias licencias (en la carpeta `LICENSES` de cada crate).
- `native/ui/icons`: iconos de [Lucide](https://lucide.dev), con licencia ISC ([texto](native/ui/icons/LICENSE)).

<a href="https://slint.dev"><img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" alt="Hecho con Slint" width="120"></a>
