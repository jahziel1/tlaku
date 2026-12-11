# Diseño de la fase T3: HTTPS y PWA para la tablet

Complementa [diseno-tablet-t2.md](diseno-tablet-t2.md) (secciones 2, 6 y 9) y las secciones 2.2, 2.5 y 2.6
de [plan-mcp-y-tablet.md](plan-mcp-y-tablet.md). **Es un diseño: no hay código de T3 todavía.** Investigación
hecha el 2026-12-10; lo que no se pudo confirmar con una fuente primaria va marcado **[por confirmar]**.

Objetivo: que la tablet abra el editor en un **contexto seguro** (HTTPS) para tener datos cifrados en la
Wi-Fi, `getCoalescedEvents` (trazos con más puntos), cámara en vivo, service worker y PWA instalable en
pantalla completa, sin que el usuario tenga que entender de certificados.

## 1. Hechos confirmados

| Hecho | Plataforma | Fuente |
|---|---|---|
| Una raíz instalada a mano (perfil) **no** es de confianza para sitios web hasta activarla en Ajustes > General > Información > Ajustes de confianza de certificados | iOS, iPadOS | https://support.apple.com/en-us/102390 · https://support.apple.com/guide/deployment/depb5eff8914 |
| Un perfil descargado desde un sitio o correo se instala desde Ajustes (aviso «Perfil descargado», General > VPN y gestión de dispositivos); si no se instala en 8 minutos se borra solo | iOS, iPadOS | https://support.apple.com/guide/iphone/install-or-remove-configuration-profiles-iph68d6f6f1f/ios · https://support.apple.com/en-us/102400 (resultado de búsqueda; la página no se pudo abrir) |
| Safari baja un perfil de configuración si la respuesta trae `application/x-apple-aspen-config` | iOS | https://developer.apple.com/library/archive/documentation/NetworkingInternet/Conceptual/iPhoneOTAConfiguration/profile-service/profile-service.html |
| El límite de 398 días **no afecta** a certificados emitidos por raíces agregadas por el usuario o el administrador. Las reglas de 825 días, SAN obligatorio, `serverAuth` y RSA >= 2048 son de la política general | iOS, iPadOS, macOS | https://support.apple.com/en-us/102028 · https://support.apple.com/en-us/103769 |
| El código abierto de `trustd` implementa restricciones `iPAddress` (compara dirección y máscara; 8 bytes IPv4, 32 IPv6). Que Safari las aplique a raíces del usuario en el sistema real **[por confirmar]** | iOS, iPadOS | https://github.com/apple-oss-distributions/Security (`trust/trustd/nameconstraints.c`) |
| Si el certificado trae Key Usage, un servidor con suites ECDHE debe tener `digitalSignature` (iOS 18.4 corta la conexión si no) | iOS 18.4 | https://developer.apple.com/forums/thread/780430 (foro; vale para Network framework, en Safari **[por confirmar]**) |
| `getCoalescedEvents()` y `onpointerrawupdate` llevan `[SecureContext]` | Web | https://www.w3.org/TR/pointerevents3/ |
| Safari 18.2 (iPadOS 18.2) agregó `getCoalescedEvents` y `getPredictedEvents` | iPadOS | https://webkit.org/blog/16301/webkit-features-in-safari-18-2/ · https://developer.apple.com/documentation/safari-release-notes/safari-18_2-release-notes |
| `http://192.168.x.x` **no** es contexto seguro; solo `https`, `127.0.0.0/8`, `localhost` y similares | Web | https://developer.mozilla.org/en-US/docs/Web/Security/Secure_Contexts |
| Instalar una PWA exige HTTPS y manifiesto; el service worker **no** es requisito de instalación | Chrome, Safari | https://developer.mozilla.org/en-US/docs/Web/Progressive_web_apps/Guides/Making_PWAs_installable · https://web.dev/articles/install-criteria |
| Un manifiesto con `display: standalone` o `fullscreen` abre la página como app de Inicio; iOS 16.4 o posterior instala desde el menú Compartir de Safari, Chrome, Edge y Firefox | iOS, iPadOS | https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/ |
| Safari 17 copia las cookies al agregar un sitio al Dock (Mac); las apps de Inicio de iOS no están documentadas igual **[por confirmar]** | Mac / iOS | https://webkit.org/blog/14205/ |
| Las apps con API >= 24 no confían en CA del usuario salvo que lo pidan; los navegadores son aparte | Android | https://developer.android.com/privacy-and-security/security-config · https://android-developers.googleblog.com/2016/07/changes-to-trusted-certificate.html |
| Desde Android 11 una app no puede lanzar la instalación de una CA: se hace a mano en Ajustes > Seguridad > Cifrado y credenciales > Instalar desde almacenamiento > Certificado de CA, con el archivo en una carpeta visible (Descargas). Pide tener bloqueo de pantalla | Android 11-15 | https://httptoolkit.com/blog/android-11-trust-ca-certificates/ · https://commonsware.com/R/pages/chap-security-004 · https://support.google.com/pixelphone/answer/2844832 (aviso del bloqueo; esa página describe el certificado Wi-Fi) |
| Chrome en Android honra el almacén de CA del usuario (fuente secundaria; no hay página primaria de Chrome que lo diga) **[por confirmar]** | Android | https://httptoolkit.com/blog/chrome-android-certificate-transparency/ · https://docs.mitmproxy.org/stable/concepts/certificates/ |
| Chromium usa su propio verificador (en Android desde Chrome 114, por defecto en 115) y tiene la política y bandera `EnforceLocalAnchorConstraints`: las restricciones de nombre de anclas locales se aplican. En Edge está activa desde 112 y es obligatoria desde 128. En **Chrome Android** concreto **[por confirmar]** | Chrome, Edge | https://chromium.googlesource.com/chromium/src/+/main/net/data/ssl/chrome_root_store/faq.md · https://learn.microsoft.com/en-us/deployedge/microsoft-edge-policies/enforcelocalanchorconstraintsenabled |
| El tope de validez de hojas (398 días; 200 desde 2026-03-15; 100 desde 2027-03-15; 47 desde 2029-03-15) se comprueba en Chromium **solo si la raíz es conocida** (`is_issued_by_known_root`). Un informe de 2026 dice que el WebView de Android lo aplicó a una raíz del usuario **[por confirmar]** | Chromium | https://chromium.googlesource.com/chromium/src/+/main/net/cert/cert_verify_proc.cc · https://blog.nviso.eu/2026/07/22/intercepting-android-webview-traffic-under-new-certificate-validity-requirement-by-chromium/ |
| El service worker no se registra si el certificado de la página da error («An SSL certificate error occurred when fetching the script»). El estándar no lo dice: es comportamiento del navegador; en versiones actuales **[por confirmar]** | Chrome (y otros) | https://v1.mswjs.io/docs/recipes/using-local-https (secundaria) · https://w3c.github.io/ServiceWorker/ (no menciona certificados) |
| Android resuelve `.local` (mDNS) desde noviembre de 2021 (no por VPN ni datos móviles); hay reportes mixtos en 12 y en fabricantes | Android | https://source.android.com/docs/core/architecture/modular-system/dns-resolver |
| `mkcert` (BSD-3): raíz de 10 años con `MaxPathLen 0`, hojas de 2 años y 3 meses, SAN con IP; **no usa `nameConstraints`**; la clave de la raíz «da poder total para interceptar» y no debe compartirse; en iOS reparte la raíz por AirDrop, correo o servidor HTTP | Referencia | https://github.com/FiloSottile/mkcert (README y `cert.go`) |
| `rcgen` 0.14.12 (MIT o Apache-2.0) soporta `NameConstraints` con `GeneralSubtree::IpAddress(CidrSubnet)` y `DnsName`, y escribe la extensión **crítica**; `CertificateParams::name_constraints`; `signed_by(clave, Issuer)` | Rust | https://github.com/rustls/rcgen (fuente `certificate.rs`, v0.14.7) · https://crates.io/crates/rcgen |
| `axum-server` 0.9.2 (MIT): función `tls-rustls-ring` (usa `ring`, igual que el `rustls` del proyecto); desde `axum` 0.8 | Rust | https://crates.io/crates/axum-server · https://github.com/programatik29/axum-server |

## 2. Opciones comparadas

### (a) Raíz propia por instalación, con `nameConstraints` a rangos privados

La app crea una raíz ECDSA P-256 la primera vez que se usa HTTPS, la limita a IP privadas y firma hojas
cortas para la IP actual de la PC. La tablet instala **la raíz una sola vez**.

- **Seguridad:** cifra y autentica a la PC; la clave solo vive en esta PC. Si la clave se filtra, el daño
  lo acota `nameConstraints` (sección 5). Mayor riesgo: entregar la raíz por HTTP puede ser sustituida por un
  atacante en la Wi-Fi durante la instalación (se mitiga con la huella y envío por AirDrop o cable).
- **Pasos del usuario:** iPad: abrir enlace en Safari, permitir, instalar en Ajustes, activar confianza total
  (4 pantallas). Android: bajar el `.crt`, Ajustes > Seguridad > Instalar certificado (4 a 5 pantallas, varía
  por fabricante). Una vez por tablet y por PC.
- **Da:** contexto seguro, cifrado, `getCoalescedEvents`, cámara en vivo, Wake Lock, service worker, PWA
  instalable y pantalla completa.
- **Riesgos:** la fricción de instalar; que una plataforma no aplique las restricciones (**[por confirmar]**
  iOS y Chrome Android); que Chrome Android limite la validez de hojas de raíces del usuario (se evita con
  hojas de 30 días); Android muestra aviso permanente de «la red puede estar supervisada» **[por confirmar]**;
  la PWA queda atada a la IP (sección 4.9).

### (b) Certificado autofirmado, con la advertencia aceptada a mano

- **Seguridad:** cifra contra quien solo escucha, pero no autentica: cualquiera en la Wi-Fi puede hacerse pasar
  por la PC, y se enseña al usuario a aceptar advertencias. Cada hoja nueva repite la advertencia.
- **Pasos:** «Avanzado > Continuar» (Chrome) o «Mostrar detalles > visitar este sitio web» (Safari); ninguna
  instalación.
- **Da:** el esquema es `https`, así que `isSecureContext` debería dar verdadero y `getCoalescedEvents` (atributo
  `[SecureContext]`) debería existir **[por confirmar en Chrome y Safari reales]**. **El service worker no se
  registra** con error de certificado en Chrome (reportes, ver sección 1) y sin él no hay PWA útil (Chrome
  ofrece instalar solo con HTTPS válido, **[por confirmar]** con excepción aceptada). El WebSocket `wss` con
  certificado no confiable es el punto más débil: en Safari la excepción aceptada para la página puede no valer
  para `wss` **[por confirmar]**, y toda la app depende de `/design/ws`.
- **Riesgos:** puede no funcionar en iPad; mala práctica de seguridad.
- **Veredicto:** no se ofrece de entrada. La página de diagnóstico (etapa 6) mide qué da realmente en cada
  dispositivo; si un día resulta útil, se agrega como modo «sin instalar» con advertencia.

### (c) Seguir con HTTP

- **Seguridad:** el código de emparejamiento, la cookie y el diseño van en claro; vale en redes de confianza.
- **Pasos:** ninguno (es T2).
- **Da:** el editor táctil actual; **sin** `getCoalescedEvents` (trazos con menos puntos), sin cámara en vivo
  (hoy se usa `<input capture>`), sin Wake Lock, sin service worker, sin PWA.
- **Riesgos:** espionaje y suplantación en Wi-Fi compartidas.
- **Veredicto:** se queda como **modo de respaldo**, claramente rotulado.

### (d) Combinaciones y descartes

| Combinación | Qué es | Veredicto |
|---|---|---|
| **a + c** | HTTPS recomendado; HTTP como interruptor «Sin cifrar» en el diálogo (el mismo del T2) | **Elegida** |
| a + b | HTTPS con raíz y, si falla, la advertencia | No: dos caminos que probar y entrenar a aceptar advertencias |
| a por IP, luego a por `.local` | Mismo mecanismo con un nombre estable que sobrevive a cambios de IP | Decisión pendiente (sección 4.9) |
| Dominio público con DNS a IP privada (como Plex) | Certificado de una CA pública para un nombre que apunta a la IP local | Descartada: obliga a tener servidor y dominio, a repartir una clave privada compartida o a emitir en línea para cada usuario, y no funciona sin Internet |
| Túnel o relevo en la nube | La tablet entra por Internet | Descartada: rompe «solo red local» y la política de privacidad |

## 3. Recomendación

**(a) + (c): HTTPS con raíz propia por instalación limitada por `nameConstraints`, con HTTP como respaldo
explícito.** Razones:

1. Es la única opción que da **todo** lo que T3 promete (PWA, service worker, coalescidos, cifrado) y con
   autenticación real.
2. Una sola instalación por tablet, y después las hojas se renuevan solas aunque cambie la IP.
3. `nameConstraints` (IP privadas y un nombre inexistente) reduce el daño de una clave filtrada, a diferencia de
   `mkcert`, que no lo hace.
4. El HTTP de T2 se conserva para quien no quiere instalar nada, sin trampa: el diálogo lo dice.
5. Todo lo incierto (¿las plataformas aplican las restricciones? ¿qué hace Chrome Android con la validez?) se
   resuelve con una prueba de unos minutos en un iPad y un Android, sin cambiar el diseño.

**Decisión que necesita el dueño del proyecto antes de la etapa 1:** ¿entran nombres `.local` en las
restricciones? Cambiarlas después obliga a reinstalar la raíz en todas las tablets. Recomendación: **no** por
ahora (solo IP), porque ampliar a `*.local` también amplía lo que una clave filtrada podría suplantar y el
soporte de mDNS en Windows y Android es irregular **[por confirmar]**. El costo: la PWA instalada queda atada a
la IP (sección 4.9).

## 4. Diseño técnico de la opción recomendada

Código nuevo en `apps/desktop/src-tauri/src/design_remote/tls/` (módulo hermano de `pairing.rs`).

### 4.1 Dónde se guardan la clave y los certificados

| Archivo | Contenido | Dónde |
|---|---|---|
| `root.key.pem` | Clave privada de la raíz (PKCS#8, ECDSA P-256) | `<app_local_data_dir>/design_remote/tls/` (carpeta local, **no** `app_data_dir`: en Windows el Roaming se copia entre equipos) |
| `root.crt.pem` y `root.crt.der` | Certificado público de la raíz | Misma carpeta |
| (hoja) | Clave y certificado de la hoja | **Solo en memoria**: se generan al encender y cada vez que hacen falta |

- Permisos: carpeta `0700` y archivos `0600` en macOS y Linux; en Windows se confía en la ACL del perfil del
  usuario (hereda de `AppData\Local`). Escritura atómica (archivo temporal y renombrar). La carpeta nunca entra
  en exportaciones ni en la telemetría.
- Endurecimiento opcional (etapa 6): cifrar la clave con el almacén del sistema (DPAPI, Llavero, secret service).
  Se deja fuera del primer corte porque agrega dependencias por plataforma y la clave ya está acotada.
- Identidad de la raíz: `CN = "Tlaku (<nombre de la PC>) <8 hex>"`, `O = "Tlaku"`, serie aleatoria de 128 bits.
  El nombre sirve para reconocerla en la lista de la tablet; no lleva datos del usuario.
- Vigencia de la raíz: **5 años** (la restricción de nombres ya acota el riesgo; renovar obliga a reinstalar). El
  diálogo avisa 30 días antes.
- **Si se borran** (o la clave no corresponde al certificado): al encender HTTPS la app crea una raíz **nueva**
  y avisa en el diálogo «El certificado cambió: instala el nuevo en cada tablet». La raíz vieja queda inútil en
  las tablets (nadie tiene su clave). Si falta solo `root.crt.*`, se reconstruye desde la clave.
- **Rotación:** de la raíz, solo por «Regenerar» o vencimiento. De la hoja, automática (4.2).

### 4.2 La raíz, las restricciones y las hojas por IP

Raíz (`rcgen`, `IsCa::Ca(BasicConstraints::Constrained(0))`, `KeyCertSign` y `CrlSign`, EKU `serverAuth`):

| Restricción (`nameConstraints`, crítica) | Valor |
|---|---|
| `permitted iPAddress` | `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16` (igual que `net::is_lan_v4`) |
| `permitted dNSName` | `tlaku.invalid` (un nombre que no puede existir: así **ningún** dNSName público se acepta) |
| `permitted uniformResourceIdentifier` | `tlaku.invalid` (por la misma razón) |
| IPv6 | No se permite (el servidor de T2 es solo IPv4) |

Hoja (se firma con la raíz, `rcgen::CertificateParams::signed_by`):

- **SAN: solo `iPAddress`**, con todas las IP privadas de la PC en ese momento (`net::local_addrs()`), y
  `CN = "Tlaku design server"` (con espacios, nunca una IP ni algo con forma de host: LibreSSL compara un CN con forma de host contra las restricciones `dNSName` y rechazaba «Tlaku» a secas).
- ECDSA P-256 nueva en cada generación; `KeyUsage = digitalSignature` (obligatorio en iOS 18.4 para ECDHE) y
  `ExtendedKeyUsage = serverAuth`; no es CA.
- **Validez 30 días**, con `notBefore` un día atrás (relojes de tablets mal puestos). Con 31 días totales queda
  por debajo de los topes de Chromium (200, 100 y 47 días) hasta 2029, aunque Chrome los aplique a raíces locales.
- **Renovación:** al encender el servidor, cuando quedan menos de 10 días, y cuando la IP elegida deja de estar
  en el SAN (cambio de DHCP o de red). Es una hoja nueva firmada por la misma raíz: **la tablet no reinstala
  nada**. El servidor cambia de hoja en caliente con un `ResolvesServerCert` sobre `ArcSwap` (las conexiones
  vivas no se cortan).

### 4.3 TLS en el servidor y puertos

- Dependencias nuevas: `rcgen` 0.14 (MIT o Apache-2.0, con `ring`; sin `x509-parser`: la raíz se reconstruye con
  `Issuer::new(params, clave)` desde los mismos parámetros) y `axum-server` 0.9 con `tls-rustls-ring` (MIT).
  `rustls` 0.23 con `ring` ya está en `Cargo.toml`. Alternativa descartada: `tokio-rustls` a mano con `hyper-util`,
  que obliga a escribir el bucle de aceptación. Verificar con `cargo deny check licenses sources` en la etapa 1.
- `ServerConfig` con `alpn_protocols = ["http/1.1"]` (el WebSocket de `axum` 0.8 solo trae HTTP/1.1; sin
  esto `axum-server` podría negociar h2). TLS 1.3 y 1.2.
- **Puertos** (sí se puede HTTP y HTTPS a la vez, siempre en puertos distintos; `axum-server` no mezcla ambos en
  uno **[por confirmar]**):

| Puerto | Protocolo | Cuándo | Qué sirve |
|---|---|---|---|
| 47803 | **HTTPS** (modo HTTPS) o HTTP (modo sin cifrar) | Mientras el servidor de diseño está encendido | Lo de T2: interfaz, `POST /design/pair`, `/design/ws` |
| 47804 (o uno libre) | HTTP | **Solo** mientras el panel «Instalar certificado» está abierto, máximo 10 min | `/setup`, `/tlaku-root.cer`, `/tlaku.mobileconfig` (4.4) |

  Nunca se sirve HTTP y HTTPS en el mismo puerto, ni hay redirección entre ellos.
- `Server::start` recibe `Option<TlsConfig>`. Los filtros de `gate` no cambian salvo `origin_matches`: hoy solo
  acepta `http://`; el servidor de diseño usa una versión con esquema (no se toca `remote/`, que sigue en HTTP).
- La cookie de sesión pasa a `Secure` y al prefijo `__Host-` (`__Host-tlaku_design`: exige `Secure`, `Path=/` y
  sin `Domain`) en modo HTTPS. En HTTP queda como hoy.

### 4.4 Cómo se reparte la raíz a la tablet

La raíz es pública (sin la clave), pero **su integridad importa**: si alguien en la Wi-Fi cambia el archivo
durante la descarga, la tablet confía en la raíz del atacante, sin restricciones. Por eso hay tres vías:

| Vía | Seguridad | Cuándo |
|---|---|---|
| **Enviar el archivo** (AirDrop, cable, Nearby Share, nube) desde «Guardar certificado…» en el diálogo | Alta | Recomendada; la única fiable si la Wi-Fi no es de confianza |
| **Descargar por el puerto 47804** con el QR de instalación | Media: HTTP en claro, ventana corta | La más cómoda; el diálogo muestra la **huella SHA-256** para comparar con la que enseña la tablet |
| Escribir la dirección a mano | Media | Sin cámara |

- `/setup`: página HTML estática bilingüe, sin JavaScript, que detecta iPad o Android por `User-Agent` y muestra
  los pasos de 4.5. CSP: `default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none';
  form-action 'none'; frame-ancestors 'none'`. Solo para pares locales y `Host` IP, como el servidor principal.
- `/tlaku.mobileconfig` (iOS): perfil sin firmar con una carga `com.apple.security.root`
  (`PayloadContent` = DER, `PayloadCertificateFileName`, `PayloadDisplayName`, UUID aleatorio) y tipo
  `application/x-apple-aspen-config`. iOS lo marcará «No firmado» en rojo; la guía lo explica. El archivo no
  lleva nombre del usuario ni de la red.
- `/tlaku-root.cer` (Android): DER, `application/x-x509-ca-cert`, `Content-Disposition: attachment`, nombre con
  los 8 primeros caracteres de la huella.
- El listener se abre desde un comando nuevo del diálogo («Instalar certificado») y se cierra al cerrar el panel,
  a los 10 minutos, o al apagar el servidor.

### 4.5 Pasos que ve el usuario

**iPad (iPadOS 16.4 o posterior):** (1) escanear el QR y abrir en **Safari**; (2) tocar «Descargar perfil» y
«Permitir»; (3) Ajustes > «Perfil descargado» > Instalar (pide el código del iPad; aparece una advertencia de
raíz sin firmar); (4) Ajustes > General > Información > Ajustes de confianza de certificados > activar
«Tlaku (…)». Hay 8 minutos desde la descarga. Con «Protección de dispositivo robado» activa puede pedir
Face ID o un retraso fuera de lugares conocidos **[por confirmar]**.

**Android 11 a 15:** (1) bajar el `.crt` (queda en Descargas); (2) Ajustes > Seguridad y privacidad > Más
seguridad > Cifrado y credenciales > Instalar un certificado > **Certificado de CA** > «Instalar de todos
modos»; (3) elegir el archivo; (4) comprobar la huella en Credenciales de usuario. Los nombres de menú cambian
según el fabricante y la versión (Samsung, Xiaomi) **[por confirmar]**; requiere bloqueo de pantalla.

### 4.6 Cómo cambia el QR

En modo HTTPS el diálogo muestra **dos pasos**:

1. **Paso 1, una vez por tablet:** QR a `http://ip:47804/setup` (solo vivo mientras el panel está abierto),
   huella y botón «Guardar certificado…». Se pliega solo cuando una tablet abre una sesión HTTPS con éxito por
   primera vez. Si el servidor ve un apretón TLS rechazado por `certificate unknown` de una IP local, el diálogo
   avisa «una tablet intentó abrir y aún no confía en el certificado» **[por confirmar si rustls entrega ese
   dato con `axum-server`]**.
2. **Paso 2:** QR a `https://ip:47803/#pair=<código>` (el de T2, con `https`). Sigue en el fragmento, un uso, 2 min.

`DesignStatus` agrega: `tls: bool`, `setup_url`, `setup_qr_svg`, `root_fingerprint`, `root_not_after`,
`root_regenerated: bool`. `pair_url` y `url` salen con `https` o `http` según el modo.

### 4.7 CSP y cabeceras

Solo en modo HTTPS: `connect-src 'self' wss://<host>` (en lugar de `ws://`); `worker-src 'self'` (sin `blob:` si
nada lo usa; hoy se mantiene `blob:`); `manifest-src 'self'` ya está. Se mantiene `default-src 'none'`, sin
`unsafe-eval`. No se agrega `Strict-Transport-Security`: el navegador lo ignora en direcciones IP. El manifiesto y `sw.js` se
sirven con `Content-Type` correcto (`application/manifest+json`, `text/javascript`); `sw.js` con
`Cache-Control: no-cache`. La prueba `tests.rs` que fija la CSP se actualiza para los dos modos.

### 4.8 Revocación: «Olvidar certificado» y regenerar

| Acción | Dónde | Qué hace |
|---|---|---|
| «Olvidar esta tablet» | Diálogo de la PC | Ya existe (T2): expulsa la sesión; la raíz sigue instalada en esa tablet |
| «Regenerar certificado de confianza» | Diálogo de la PC (confirmación) | Borra la raíz y su clave, crea otra, expulsa todas las sesiones y reinicia el servidor. Las raíces viejas quedan inútiles (la clave ya no existe) |
| Quitar la raíz de la tablet | Guía de `/setup` y manual | iPad: Ajustes > General > VPN y gestión de dispositivos > perfil > Eliminar. Android: Ajustes > Seguridad > Cifrado y credenciales > Credenciales de usuario > eliminar |

No hay CRL ni OCSP: las anclas locales no los usan; la defensa es que la clave se destruye y la raíz nueva tiene
otro nombre y serie.

### 4.9 Manifiesto y service worker

- **Manifiesto** `apps/desktop/public/manifest.webmanifest`: `name` y `short_name` «Tlaku», `id` y `start_url` `/`,
  `scope` `/`, `display: "standalone"` con `display_override: ["fullscreen", "standalone"]`, `orientation: "any"`,
  `theme_color` y `background_color` del tema oscuro, iconos PNG 192 y 512 (más uno `maskable`) y
  `apple-touch-icon` de 180 en `index.html` con las `meta` de app web de iOS. Los iconos son propios de Tlaku
  (sala limpia). No lleva ningún dato del usuario ni código de emparejamiento.
- **Service worker** `/sw.js` en la raíz (alcance `/`), escrito a mano (~80 líneas) y generado en la
  compilación con una lista de precarga (los archivos con huella de `dist/assets/`, `index.html`, manifiesto e
  iconos) y un identificador de compilación (`versión de la app + hash corto del commit`). Sin Workbox: es
  auditable y encaja con la CSP.
  - Caché `tlaku-shell-<build>`; en `activate` borra las que no coincidan.
  - **Solo cachea código de la app**: las rutas de la lista de precarga. Navegación: red primero y, si no hay
    red, `index.html` cacheado (la tablet muestra «No encuentro la PC» en vez de la página de error). Cualquier otra
    petición (`/design/*`, `POST`, el WebSocket, imágenes de calco) **ni se intercepta**.
  - **Nunca** se guarda un diseño, una imagen, una respuesta de la API ni el código de emparejamiento; el
    `hello` del WebSocket lleva el identificador de compilación del servidor y, si no coincide con el del
    service worker, la página llama a `registration.update()` y pide recargar.
  - Se registra solo cuando `location.protocol === 'https:'` y es el modo tablet (la ventana de escritorio de
    Tauri no lo registra).
- **La PWA queda atada al origen `https://<IP>:47803`.** Si la IP cambia, la app instalada deja de abrir: hay
  que recomendar **IP fija o reserva en el router**, la pantalla de error de la PWA debe decir la dirección
  nueva, y la hoja se renueva sola (en una pestaña de Safari o Chrome sigue funcionando). Un nombre `.local`
  lo resolvería, con las salvedades de la sección 3.
- **iPad y las cookies:** una app de Inicio puede tener un almacén de cookies separado del de Safari **[por
  confirmar]**. Si al abrir la PWA no hay sesión, hace falta emparejar dentro de ella: se agrega una
  **clave corta** de 10 caracteres base32 (mismas reglas de un uso, 120 s y 5 intentos por dirección) que se
  escribe a mano, junto al QR. Decisión de la etapa 5, tras probar en un iPad real.

### 4.10 Pantalla completa y funciones que se abren con HTTPS

- Pantalla completa: la PWA `standalone` es la vía principal en iPad y Android; además, en Android Chrome un botón
  usa `requestFullscreen()` con el toque del usuario. `viewport-fit=cover`, `100dvh`, `overscroll-behavior: none`.
  Que `requestFullscreen` sirva en iPadOS Safari **[por confirmar]**.
- `getCoalescedEvents` (y `onpointerrawupdate` en Chromium) en la herramienta de dibujo
  (`features/canvas/freehandTool.ts` ya lo usa si existe; en HTTP no estaba disponible).
- Cámara en vivo (`getUserMedia`) para el calco en lugar de `<input capture>` (`TabletEditor.tsx`); si falla, el
  respaldo actual se queda.
- Wake Lock (`navigator.wakeLock`, solo contexto seguro) para que la pantalla no se apague dibujando.
- Si la página no es contexto seguro, todo lo anterior degrada solo, como hoy.

### 4.11 Textos nuevos (`src/i18n/{es,en}/tablet.ts`)

| Clave | es | en |
|---|---|---|
| `tablet.tls.title` | Conexión cifrada (HTTPS) | Encrypted connection (HTTPS) |
| `tablet.tls.toggle` | Usar HTTPS (recomendado) | Use HTTPS (recommended) |
| `tablet.tls.off.warn` | Sin cifrar: el código y el diseño viajan en claro por la Wi-Fi. Úsalo solo en redes de confianza. | Unencrypted: the code and the design travel in the clear over Wi-Fi. Use it only on networks you trust. |
| `tablet.tls.intro` | Instala una vez el certificado de esta computadora en la tablet. Solo sirve para direcciones de redes privadas. | Install this computer's certificate on the tablet once. It only works for private network addresses. |
| `tablet.tls.step1` | Paso 1: instalar el certificado (una vez por tablet) | Step 1: install the certificate (once per tablet) |
| `tablet.tls.step2` | Paso 2: emparejar la tablet | Step 2: pair the tablet |
| `tablet.tls.fingerprint` | Huella SHA-256: compárala con la de la tablet | SHA-256 fingerprint: compare it with the one on the tablet |
| `tablet.tls.save` | Guardar certificado… | Save certificate… |
| `tablet.tls.send.hint` | Más seguro que la descarga por Wi-Fi: envíalo por AirDrop, cable o nube. | Safer than downloading over Wi-Fi: send it by AirDrop, cable or cloud. |
| `tablet.tls.setup.closes` | La descarga se cierra en {time}. | The download closes in {time}. |
| `tablet.tls.regenerate` | Regenerar certificado de confianza | Regenerate trust certificate |
| `tablet.tls.regenerate.confirm` | Se borrarán el certificado y su clave y se cerrarán todas las sesiones. Habrá que instalar el nuevo en cada tablet y quitar el viejo. | The certificate and its key will be deleted and all sessions closed. You will need to install the new one on each tablet and remove the old one. |
| `tablet.tls.changed` | El certificado cambió: instala el nuevo en cada tablet. | The certificate changed: install the new one on each tablet. |
| `tablet.tls.expires` | El certificado vence el {date}. | The certificate expires on {date}. |
| `tablet.tls.untrusted` | Una tablet intentó abrir y aún no confía en el certificado. | A tablet tried to open it and does not trust the certificate yet. |
| `tablet.pwa.install` | Instala Tlaku en la pantalla de inicio para usarlo a pantalla completa. | Install Tlaku on your home screen to use it full screen. |
| `tablet.pwa.update` | Hay una versión nueva. Recargar | A new version is available. Reload |
| `tablet.pwa.offline` | No encuentro la computadora en {addr}. Si cambió de dirección, abre Tlaku de nuevo desde su QR. | I cannot find the computer at {addr}. If its address changed, open Tlaku again from its QR code. |
| `tablet.fullscreen` | Pantalla completa | Full screen |

## 5. Riesgos de seguridad y mitigaciones

El riesgo principal: **una raíz instalada en la tablet puede suplantar sitios si su clave se filtra.**

| Riesgo | Mitigación | Límite honesto |
|---|---|---|
| Alguien obtiene `root.key.pem` (otro usuario de la PC, malware, copia de seguridad) | `nameConstraints` crítica: solo IP privadas y un nombre imposible; permisos `0600/0700`; carpeta local (no Roaming); no se exporta; «Regenerar» | Quien tenga la clave puede suplantar **cualquier servicio HTTPS por IP privada** de la red de la tablet (un router, un NAS), no sitios públicos. Y solo si la plataforma aplica la restricción |
| La plataforma no aplica `nameConstraints` a raíces del usuario | Probarlo (sección 7); la prueba del servidor ya verifica que la restricción **está en el certificado** y que `rustls-webpki` rechaza lo demás | iOS y Chrome Android **[por confirmar]**. Si una plataforma no las aplica, la raíz equivale a la de `mkcert` en esa tablet y hay que decirlo en la guía |
| Un atacante en la Wi-Fi cambia la raíz mientras se descarga por HTTP | Huella visible, envío por AirDrop o cable, ventana de 10 min en el puerto 47804, solo mientras el panel está abierto | Un atacante activo durante esa ventana puede salirse con la suya: por eso se recomienda enviar el archivo |
| Un atacante pide una hoja | La raíz solo firma dentro del proceso de la app; no hay una API que firme para otros | — |
| Relojes mal puestos en la tablet | `notBefore` un día atrás | Una tablet con la fecha muy errónea seguirá fallando |
| Más superficie: un puerto HTTP más | Cerrado salvo el panel; solo archivos públicos; pares locales y `Host` IP; sin cookies; CSP estricta | — |
| El usuario instala la raíz y la olvida | Vence a 5 años con aviso; la guía dice cómo quitarla; el diálogo muestra la huella | Android muestra aviso de red supervisada **[por confirmar]** |
| Raíz y clave con el mismo nombre en dos PC | El nombre incluye el nombre de la PC y 8 hex | — |
| Cifrado débil o suites viejas | `rustls`: TLS 1.2 y 1.3 con suites modernas, `ring` | — |
| Rotura silenciosa al actualizar el navegador (Chrome acorta topes de validez) | Hojas de 30 días | Una política nueva sobre raíces del usuario no se puede prever |

Qué hace `nameConstraints` según plataforma:

| Plataforma | Estado |
|---|---|
| Chrome y Edge en escritorio | Se aplican a anclas locales (activo en Edge 112, obligatorio en 128; en Chrome tras su propia política) |
| Chrome Android | Verificador propio desde Chrome 115; la bandera existe para Android **[por confirmar que se aplique al almacén de usuario]** |
| Safari en iOS y iPadOS | El código abierto de `trustd` lo implementa para IP; en el sistema real y con raíces instaladas por el usuario **[por confirmar]** |
| Apps nativas de Android (API >= 24) | No confían en el almacén de usuario por defecto: no se ven afectadas ni sirven |
| Lo que **no** limita en ninguna | La clave filtrada sigue siendo poder sobre las IP privadas y sobre las redes domésticas; tampoco evita que la raíz se use para otros fines que acepte la plataforma (se reduce con el EKU `serverAuth` de la raíz, que algunos verificadores ignoran en anclas **[por confirmar]**) |

## 6. Plan de implementación en etapas

Cada etapa cabe en unos 150k de contexto, no toca más archivos que los indicados y termina con las pruebas de su
área en verde. Orden: lo que no necesita dispositivos primero.

| Etapa | Qué | Archivos | Pruebas |
|---|---|---|---|
| **T3-1 Autoridad** | `tls/ca.rs` (raíz, restricciones, hoja, huella), `tls/store.rs` (guardar, cargar, permisos, regenerar), dependencia `rcgen` | `src-tauri/Cargo.toml`, `design_remote/tls/{mod,ca,store}.rs`, `THIRD_PARTY.md` si hace falta | Unitarias: la hoja para `192.168.1.20` pasa por `rustls-webpki` con la raíz; una hoja para `8.8.8.8` o un `dNSName` firmada con la misma raíz **no pasa**; hoja de 30 días; el DER decodifica la extensión crítica; permisos 0600; clave borrada genera raíz nueva; `cargo deny` |
| **T3-2 Servidor TLS** | `Server::start` con `Option<TlsConfig>`, `axum-server`, ALPN `http/1.1`, `ResolvesServerCert` con recarga, `origin_matches` con esquema, CSP `wss`, cookie `Secure`/`__Host-` | `server.rs`, `mod.rs` (arranque), `Cargo.toml` | `tests.rs`: cliente `rustls` con la raíz, GET y WebSocket sobre TLS (con `tungstenite::client`), CSP y cookie por modo, hoja renovada sin cortar conexión, el modo HTTP sigue igual |
| **T3-3 Instalación** | Servidor `/setup`, `mobileconfig`, `.cer`, listener temporal, comandos nuevos (`design_remote_setup_open/close`, `design_remote_tls_regenerate`, `design_remote_save_root`), `DesignStatus` ampliado, QR de los dos pasos, `design_remote_set_config` con `tls` | `design_remote/{setup.rs,mod.rs}`, `docs/app-api/diseno-tablet.md`, `capabilities` si aplica | `tests.rs`: el puerto 47804 solo vive con el panel; `Content-Type`; el plist sin claves privadas; huella igual en la API y en el archivo; pares no locales rechazados. Recordatorio: `rename_all = "snake_case"` en los comandos |
| **T3-4 Diálogo de la PC** | Modo HTTPS, pasos 1 y 2, huella, guardar certificado, regenerar, avisos; textos es y en; manual 06c con guía por plataforma | `features/tablet/TabletDialog.tsx`, `src/api/*` (tipos y mock), `i18n/{es,en}/tablet.ts`, `docs/manual/06c-disenar-desde-tablet.md` | vitest de `TabletDialog` (modos, pasos, confirmación de regenerar); textos es y en distintos |
| **T3-5 PWA** | Manifiesto, iconos, `sw.js` generado, registro condicionado, aviso de versión, `hello` con compilación, clave corta si hace falta | `apps/desktop/public/{manifest.webmanifest,icons}`, `scripts/gen-sw.mjs`, `vite.config.ts`, `index.html`, `features/tablet/{boot,pwa}.ts`, `server.rs` (MIME) | vitest de la lógica pura (qué se cachea, nunca `/design/*`), prueba de que el `sw.js` generado lista solo archivos de `dist`; prueba del servidor para el tipo de contenido |
| **T3-6 Uso de HTTPS y diagnóstico** | Cámara en vivo, Wake Lock, botón de pantalla completa, coalescidos en dibujo, página `/diag` (`isSecureContext`, SW, coalescidos, `pointerType`, presión, `wss`) | `features/tablet/*`, `features/canvas/freehandTool.ts`, `features/camera/*`, ruta `/diag.html` | vitest con eventos sintéticos y `isSecureContext` falso/verdadero; degradación en HTTP |

Cierre de cada etapa: `cargo fmt`, `cargo clippy -D warnings`, `cargo test -p` del crate, `cargo deny` (T3-1 y
T3-2), `tsc`, `eslint` y `vitest` de lo tocado; todo al final.

## 7. Qué no se puede probar sin dispositivos reales

| Prueba | Dispositivo | Por qué |
|---|---|---|
| Safari acepta o rechaza la hoja de una raíz del usuario **con y sin** `nameConstraints` (y rechaza una hoja fuera de rango) | iPad (iPadOS 17/18) | Es el dato que decide el riesgo; el código abierto no es el sistema real |
| Que la instalación del perfil y la confianza total salgan como en la guía (incluye «Protección de dispositivo robado») | iPad | Cambia con la versión |
| Chrome Android con raíz de usuario: ¿acepta hojas, aplica restricciones, aplica el tope de validez (30 días contra 200/100/47)? | Android 11, 13 y 15 | El informe de 2026 sobre WebView es ambiguo |
| Pasos de instalación en Samsung, Xiaomi y Pixel; aviso de red supervisada | 3 fabricantes | Los menús difieren |
| `isSecureContext`, registro del service worker, `getCoalescedEvents` y `wss` con la advertencia aceptada (opción b) | iPad Safari, Chrome Android | Decide si existe una opción sin instalar |
| Cookies entre Safari y la PWA agregada a Inicio; si hace falta la clave corta | iPad | No está documentado |
| `getCoalescedEvents` con Apple Pencil, S Pen y Surface: más puntos, sin retraso | iPad Pro, Samsung, Surface | Los simuladores no dan estos eventos |
| Instalar la PWA, pantalla completa, reapertura tras cambio de IP | iPad y Android | Atada al origen |
| `.local` (mDNS) en PC Windows hacia iPad y Android | Windows 10/11 + dos tablets | Soporte irregular |
| Cámara en vivo por HTTPS en tablets | iPad y Android | Permisos del navegador |

Mientras no haya dispositivos, las etapas T3-1 a T3-5 se validan con `rustls-webpki` (la restricción está en el
certificado y la cadena la respeta) y con el servidor real en pruebas automáticas. La tabla de resultados de la
página `/diag` se guarda en `docs/` cuando se prueben los dispositivos.

### 7.1 Resultado en el simulador de iPad (2026-12-10)

Simulador «iPad Pro 11-inch (M5)», iPadOS 27.2, Safari, con la app real (compilación de depuración) en HTTPS.
La raíz se instaló con `xcrun simctl keychain <dispositivo> add-root-cert`, que equivale a instalarla con
confianza total; el perfil `.mobileconfig` y sus pantallas de ajustes **no** se probaron. Se usaron hojas de prueba
firmadas con la misma raíz y servidas con `openssl s_server`.

| Prueba | Resultado |
|---|---|
| Hoja de la app (`192.168.68.57`, dentro de las `nameConstraints`) | Abre sin aviso |
| Hoja firmada por la misma raíz para `127.0.0.1` (fuera de las restricciones) | **Rechazada**: «Esta conexión no es privada» |
| Control: hoja para `127.0.0.1` firmada por otra raíz **sin** restricciones, también instalada | Abre: el rechazo anterior se debe a las `nameConstraints`, no a la dirección |
| `/diag.html`: `isSecureContext` | sí |
| `/diag.html`: `getCoalescedEvents` / `pointerrawupdate` | sí / no |
| Emparejar con el enlace del QR, editor y `wss` | Funciona: «Al día con la computadora». Un trazo con el dedo («Dibujar con el dedo») llega a la ventana de la PC |

**Conclusión:** Safari de iPadOS **aplica** las `nameConstraints` de una raíz instalada por el usuario, así que la
opción recomendada (sección 4) es segura en iPad. Siguen pendientes en un iPad real el perfil y la confianza total
desde Ajustes, el lápiz (presión, inclinación, puntos coalescidos), las cookies de la PWA y Chrome en Android.

Detalle visto y corregido: si la pestaña ya estaba en `https://<ip>:47803/` y se abría el enlace con `#pair=…`,
Safari solo cambiaba el fragmento y la página seguía diciendo «no está emparejada» hasta pulsar «Reintentar». Ahora
`TabletApp.tsx` escucha `hashchange` y canjea el código nuevo.

## 8. Pendientes de decisión

1. ¿`.local` en las restricciones ahora? (Recomendación: no; ver sección 3.)
2. Vigencia de la raíz: 5 años (propuesta). Más corta, menos riesgo y más reinstalaciones.
3. ¿Endurecer el almacenamiento de la clave con el sistema operativo (T3-6) o dejarlo?
4. ¿Clave corta de emparejamiento para la PWA? Se decide tras probar un iPad real.
