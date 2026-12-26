[English](README.md) | Русский

# Triphammer

Редактор карт для движка Source (Half-Life 2, Garry's Mod и другие игры на Source) для Linux и Windows. Открывает и сохраняет обычные файлы `.vmf`, собирает карты собственным компилятором и отдаёт карте больше места, чем панелям.

![Окно Triphammer: трёхмерный вид, три плоских вида и панель текстур](assets/screenshot.png)

**Это тестовая версия.** Храните копии своих карт.

Triphammer это форк [Hammer Pro](https://github.com/oracleidt/hammerpro), созданного участниками проекта HammerPro. Настройки лежат в отдельной папке, поэтому обе программы можно держать рядом. Обновления он сам не проверяет. На страницах в `docs/` во многих местах ещё написано Hammer Pro.

## Установка

Нужна видеокарта с Vulkan (на Windows подойдёт и DirectX 12) и игра, установленная через Steam.

Готовые файлы лежат на [странице релизов](https://github.com/tzarame/triphammer/releases).

| Система | Как установить |
|---|---|
| Windows 10, 11 | Распаковать `triphammer-windows-x86_64.zip` и запустить `triphammer.exe`. Windows может предупредить о неизвестном издателе: файл не подписан. |
| Debian 12, Ubuntu 22.04 и новее | `sudo apt install ./triphammer_*_amd64.deb` |
| Arch | В папке `packaging/arch`: `makepkg -si` |
| Другой Linux | Распаковать `triphammer-linux-x86_64.tar.gz` и запустить `triphammer/bin/triphammer`. |
| Любой Linux, из исходного кода | `packaging/install.sh` соберёт программу и установит её только для вас, без root. `--uninstall` удалит. |

Для сборки нужны Rust 1.95 или новее и компилятор C: `cargo build --release -p hammerpro`.

## Первые шаги

1. При первом запуске программа спросит язык, привычные клавиши и игру.
2. `Ctrl+O` открывает карту. `Shift+B` рисует блок, `Shift+E` ставит объект, `Shift+A` накладывает текстуры.
3. `F9` собирает карту и запускает её в игре.

`Ctrl+P` находит любую команду, `F1` показывает все клавиши. Дальше: [первая карта](docs/ru/getting-started/first-map.md) и [документация](docs/ru/README.md).

## Своя нейросеть

Выключено, пока вы сами этим не воспользуетесь. Подробнее: [ИИ в редакторе](docs/en/features/ai.md) (на английском).

- **Assistant** (меню MCP): чат, который видит карту и меняет её. Работает через вашу подписку Claude или ChatGPT (Claude Code или Codex) либо с моделью на вашем компьютере.
- **Генерация текстуры** (звёздочки в панели текстур): по описанию, через ваш ComfyUI или онлайн-сервис.

## Нашли ошибку?

[Создайте issue](https://github.com/tzarame/triphammer/issues): что делали, что произошло, и приложите журнал из папки `Triphammer/logs` в `~/.local/share` на Linux и в `%LOCALAPPDATA%` на Windows.

## Лицензия

MIT, см. [LICENSE](LICENSE). Проект не связан с Valve и Facepunch Studios. Source, Hammer, Half-Life и Garry's Mod являются товарными знаками их владельцев; материалов из игр здесь нет.
