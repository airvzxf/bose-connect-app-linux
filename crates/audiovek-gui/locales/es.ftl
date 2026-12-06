# AudioVek: español.
#
# Traduce los mensajes de en.ftl (el idioma de origen); ver
# CONTRIBUTING.md, "Translating the GUI".

## Ventana, barra de título y menú principal

page-overview-subtitle = Panel de control y ajustes
page-mybose-title = Mis dispositivos Bose
page-mybose-subtitle = Dispositivos Bose emparejados con esta computadora
header-back = Volver al dispositivo
header-theme = Cambiar tema claro / oscuro
header-menu = Menú principal
menu-refresh = Actualizar información
menu-mybose = Mis dispositivos Bose
menu-experimental = Funciones experimentales
menu-about = Acerca de AudioVek
menu-quit = Salir
about-comments =
    Control de auriculares y altavoces Bose sobre RFCOMM Bluetooth en Linux.
    Motor de protocolo: audiovek v{ $version }
    Bose es una marca registrada de Bose Corporation. AudioVek no está afiliado ni respaldado por Bose.

## Menú de dispositivos (arriba a la izquierda)

device-button-connecting = Conectando…
device-button-none = Sin dispositivo
device-menu-title = Dispositivos Bose emparejados
device-menu-empty = Ningún dispositivo Bose emparejado con esta computadora
device-menu-connected = { $address } · Conectado
device-menu-disconnected = { $address } · Sin conexión
device-menu-manage = Gestionar dispositivos…
bluez-down-title = BlueZ no responde
bluez-down-subtitle = No se pudo leer la lista de dispositivos emparejados

## Diálogos

dialog-cancel = Cancelar
dialog-save = Guardar
rename-title = Renombrar dispositivo
rename-body = Introduce el nuevo nombre Bluetooth del dispositivo (máximo 31 bytes):
rename-counter = { $length } / 31 bytes
forget-title = ¿Olvidar dispositivo?
forget-body = ¿Eliminar “{ $name }” ({ $address }) de la memoria del dispositivo Bose? Tendrás que volver a emparejarlo a mano.
forget-confirm = Olvidar

## Tarjeta del dispositivo

hero-connecting = Conectando a { $name }…
hero-lost = { $name } no responde
hero-lost-detail = Está apagado o fuera de alcance. La ventana se vuelve a conectar cuando regrese.
device-busy = Esperando al dispositivo…
command-failed = { $what }: no funcionó ({ $error })
hero-failed = No se pudo conectar
hero-none = Ningún dispositivo conectado
hero-pick = Elige un dispositivo para controlarlo
hero-rename = Renombrar dispositivo
hero-via-bd-addr = Conectado vía RFCOMM · BD_ADDR: { $address }
hero-via-mac = Conectado vía RFCOMM · MAC: { $address }
status-connected = ● Conectado
status-connecting = ○ Conectando…
status-disconnected = ○ Desconectado

## Audio y reproducción

group-audio = Audio y reproducción
audio-row-title = Audio en esta computadora
audio-unknown = No emparejado con esta computadora
audio-disconnected = Sin conexión de audio con esta computadora
audio-without-audio = Conectado, pero sin audio funcional desde esta computadora
audio-idle = Audio listo (en pausa)
audio-playing = Reproduciendo audio de esta computadora
audio-reconnect-hint = Conectado, pero sin audio funcional desde esta computadora. Si esperas sonido de aquí, desconecta el dispositivo y vuelve a conectarlo desde esta computadora: cuando el dispositivo inicia la conexión, BlueZ puede no abrir el audio.
media-title = Reproducción
media-subtitle = Pausa, reanuda o cambia de pista
media-previous = Pista anterior
media-play = Reproducir
media-pause = Pausar
media-next = Pista siguiente
media-nothing = No suena nada
media-paused = En pausa
media-unknown = Sonando o en pausa (la fuente no lo ha dicho)
media-playing-unknown = Sonando (la fuente no envía datos de la pista)
media-play-pause-locked = Reproduce o pausa desde los audífonos o el teléfono: esta tecla bloquearía sus controles
volume-title = Volumen del dispositivo
volume-subtitle = Volumen de la fuente que suena (0 a { $max })
volume-value = { $level } / { $max } ({ $percent }%)
avrcp-player-title = El volumen del dispositivo no llega a este equipo
avrcp-player-stopped = Este equipo reproduce en el dispositivo, pero ningún reproductor de este equipo está registrado en Bluetooth (mpris-proxy no corre): los botones del dispositivo, y su volumen cambiado desde otra app, no cambian el volumen de este equipo. El control deslizante de arriba sí funciona.
avrcp-player-missing = Este equipo reproduce en el dispositivo, pero ningún reproductor de este equipo está registrado en Bluetooth: los botones del dispositivo no cambian el volumen de este equipo. Instala mpris-proxy de BlueZ (en bluez-utils o bluez, según la distribución) y arráncalo. El control deslizante de arriba sí funciona.
avrcp-player-starting = Iniciando mpris-proxy…
avrcp-player-enable = Iniciar mpris-proxy
avrcp-player-enable-title = ¿Iniciar mpris-proxy?
avrcp-player-enable-body = Esto inicia el servicio de usuario mpris-proxy de BlueZ ahora y en cada inicio de sesión (systemctl --user enable --now mpris-proxy.service). Registra los reproductores de este equipo en Bluetooth, para que el volumen del dispositivo y sus botones de reproducir y pausar les lleguen.

## Control del auricular

group-experimental = Experimental
experimental-description = Nadie ha probado todavía estas funciones en este producto. Puede que no hagan nada o que el dispositivo las rechace. Desactívalas en el menú.
experimental-title = { $title } (experimental)
group-headset = Control del auricular
anc-title = Cancelación activa de ruido (ANC)
anc-subtitle = Cuánto se atenúa el sonido exterior
level-off = Desactivado
level-low = Bajo
level-medium = Medio
level-high = Alto
self-voice-title = Voz propia
self-voice-subtitle = Escucha tu propia voz con naturalidad durante llamadas

## Indicaciones de voz

group-voice = Voz e indicaciones
voice-prompts-title = Indicaciones de voz
voice-prompts-subtitle = Anuncios hablados de estado y batería
prompt-language-title = Idioma de las indicaciones
prompt-language-subtitle = Idioma de las indicaciones de voz
prompt-language-unknown = Desconocido ({ $code })

## Energía

group-power = Energía y batería
auto-off-title = Apagado automático
auto-off-subtitle = Apaga el dispositivo tras un tiempo sin uso para ahorrar batería
auto-off-never = Nunca
auto-off-minutes = { $minutes } min

## Fuentes emparejadas con el dispositivo Bose (multipunto)

group-multipoint = Fuentes emparejadas con el Bose (multipunto)
pairing-title = Visible para emparejar
pairing-subtitle = Permite a otros teléfonos o computadoras descubrir este Bose
sources-empty = No hay otros dispositivos emparejados
sources-empty-hint = Activa “Visible para emparejar” para conectar equipos nuevos
source-this = Esta computadora
source-active-audio = Audio activo
source-unnamed = Dispositivo { $address }
action-connect = Conectar
action-disconnect = Desconectar
action-forget = Olvidar dispositivo

## Información del dispositivo

group-info = Información del dispositivo
info-device-id = Identificador de hardware
info-bd-addr = Dirección Bluetooth física (BD_ADDR)
info-bd-addr-subtitle = Dirección MAC de hardware del módulo Bose
info-firmware = Versión de firmware
info-serial = Número de serie
info-serial-show = Mostrar número de serie
info-serial-hide = Ocultar número de serie
group-advanced = Avanzado
info-versions = Versiones

## Sin conexión, sin dispositivos emparejados, página Mis dispositivos

pairing-steps =
    1. Pon el dispositivo Bose en modo de emparejamiento: mantén pulsado su botón de Bluetooth hasta que la luz parpadee en azul.
    2. Emparéjalo desde la configuración de Bluetooth del escritorio (o con bluetoothctl).
    3. Aparecerá aquí y en el menú de dispositivos.
no-devices-title = Ningún dispositivo Bose emparejado
no-devices-body = Esta computadora no tiene ningún dispositivo Bose emparejado.
no-devices-again = Buscar de nuevo
device-connected = Conectado
device-not-connected = Sin conexión
device-in-use = En uso
action-use = Usar
action-connecting = Conectando…
connect-group-title = Conéctate a un dispositivo
connect-group-description = Elige uno de los dispositivos Bose emparejados con esta computadora.
mybose-group-title = Dispositivos Bose emparejados con esta computadora
mybose-reload = Leer de nuevo la lista de BlueZ
mybose-pair-title = Emparejar un dispositivo nuevo

## Notificaciones del escritorio e icono de la bandeja

notify-battery-critical = Batería crítica: último 5 %. Conecta el cargador ya.
notify-battery-low = Batería baja: conecta el cargador pronto.
notify-battery-threshold = La batería bajó del umbral.
tray-battery = AudioVek ({ $percent }%)
tray-disconnected = { $name }: desconectado
tray-battery-low = AudioVek: batería baja

# Party mode (SoundLink Color II)
group-party = Modo fiesta
party-description = Dos SoundLink Color II tocan la misma música: esta bocina la recibe y la reenvía a la otra.
party-title = Segunda bocina
party-other-speaker = la otra bocina
party-mode-unknown = Desconocido: la bocina no respondió
party-mode-off = Sin unir a otra bocina
party-mode-party = Fiesta: esta bocina y { $peer } tocan la misma música
party-mode-stereo = Estéreo: esta bocina toca el canal izquierdo y { $peer } el derecho
party-choice-party = Fiesta
party-choice-stereo = Estéreo
party-join = Unir con…
party-leave = Separar
party-leave-unknown = Une la otra bocina desde esta aplicación para poder separarla aquí
party-busy = Esperando a la bocina…
party-error = La bocina no lo hizo
party-lockup-title = Estas bocinas se bloquean a veces
party-lockup-body = En modo fiesta una SoundLink Color II a veces deja de responder, también con un teléfono y la aplicación de Bose. Apágala y vuelve a encenderla.
party-volume-title = Volumen
party-volume-body = El volumen que pones desde esta aplicación cambia las dos bocinas. Los botones de volumen de esta bocina solo cambian esta bocina, y los de la otra bocina no hacen nada.
party-peer-use-title = ¿Romper la fiesta?
party-peer-use-body = { $name } se unió a otra bocina desde esta aplicación y puede seguir en la fiesta. Controlarla desde aquí rompe la fiesta: la otra bocina pierde sus enlaces. Controla el volumen desde la bocina que recibe la música.
party-peer-use-confirm = Usarla de todos modos
party-rate-title = Enlace de audio desde este equipo
party-rate-ok = SBC a { $rate } kHz, como lo necesita el modo fiesta
party-rate-wrong = SBC a { $rate } kHz: con esta frecuencia el modo fiesta bloqueó las bocinas; necesita 44.1 kHz. Apaga y enciende la bocina y deja que se conecte sola, o haz que este equipo use 44.1 kHz.
party-rate-reconnect = SBC a { $rate } kHz: este equipo ya usa 44.1 kHz para los enlaces nuevos. Desconecta la bocina y vuelve a conectarla.
party-rate-fix = Usar 44.1 kHz
party-rate-fix-title = ¿Usar 44.1 kHz para el audio Bluetooth?
party-rate-fix-body = Esto escribe un ajuste de WirePlumber para que los enlaces de audio Bluetooth que abre este equipo usen 44.1 kHz en lugar de 48 kHz, para todos los dispositivos Bluetooth, y reinicia WirePlumber: el sonido se detiene un momento.
party-join-title = Unir otra bocina
party-join-body = Las dos bocinas deben estar encendidas. Elige la otra bocina (no un teléfono ni un equipo: la bocina intenta conectarse a él como bocina) y el dispositivo que toca la música.
party-join-no-peer = Primero vincula la otra SoundLink Color II con este equipo, para conocer aquí su dirección.
party-join-no-source = No hay ninguna fuente de música conectada a esta bocina. Conecta primero el audio de este equipo o un teléfono.
party-join-peer = Otra bocina
party-join-source = Música desde
party-join-confirm = Unir
party-source-this = Este equipo
party-wait-title = Esperando un minuto de silencio
party-wait-checking = Revisando el audio de este equipo…
party-wait-counting = Uniendo en { $seconds } s.
party-wait-playing = Este equipo está enviando audio a la bocina: páusalo. La cuenta regresiva vuelve a empezar cuando se detenga.
party-wait-no-link = Este equipo no tiene enlace de audio con la bocina. Vuelve a conectarla, o cancela y elige otra fuente.
party-wait-paused = En pausa en este equipo: { $music }.
party-wait-join-now = Unir ya
party-wait-hint = Las bocinas se bloquearon al unirlas mientras este equipo enviaba audio, o menos de un minuto después de que se detuvo. "Unir ya" se salta la espera con ese riesgo.

# Audio modes (QC Ultra)
group-modes = Modos de audio
modes-new = Modo nuevo
modes-full = Todos los espacios están en uso: borra un modo primero
modes-edit = Cambiar { $name }
modes-delete = Borrar { $name }
modes-delete-in-use = Cambia a otro modo para poder borrar este
modes-noise = Cancelación de ruido { $level } de 10
modes-immersive-still = audio inmersivo: fijo
modes-immersive-motion = audio inmersivo: movimiento
modes-wind = bloqueo de viento
modes-error = Los auriculares no lo hicieron
modes-new-title = Modo de audio nuevo
modes-edit-title = Cambiar modo de audio
modes-name = Nombre
modes-name-empty = Ponle un nombre al modo.
modes-name-long = El nombre es demasiado largo (máximo 31 bytes).
modes-name-reserved = Los auriculares usan este nombre para los espacios libres.
modes-name-taken = Otro modo ya tiene este nombre.
modes-noise-title = Cancelación de ruido
modes-noise-subtitle = 0 deja pasar los sonidos de alrededor, 10 es la más fuerte
modes-immersive-title = Audio inmersivo
modes-immersive-off = Apagado
modes-choice-still = Fijo: el sonido se queda frente a ti
modes-choice-motion = Movimiento: el sonido sigue tu cabeza
modes-wind-title = Bloqueo de viento
modes-wind-subtitle = Solo con la cancelación de ruido en 10
modes-delete-title = ¿Borrar modo de audio?
modes-delete-body = “{ $name }” se borra de los auriculares.
modes-delete-confirm = Borrar
