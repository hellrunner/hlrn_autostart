<p align="center"><img src="docs/icon.png" width="140" alt="hlrn_autostart"></p>
<h1 align="center">hlrn_autostart</h1>
<p align="center">Менеджер автозапуска для Windows. Показывает всё, что стартует вместе с системой, и помогает убрать лишнее.</p>
<p align="center"><a href="https://github.com/hellrunner/hlrn_autostart/releases/latest"><b>Скачать</b></a> · один exe, без установки · Windows 10 и 11, 64 бита</p>
<p align="center">
  <a href="https://github.com/hellrunner/hlrn_autostart/actions/workflows/build.yml"><img src="https://github.com/hellrunner/hlrn_autostart/actions/workflows/build.yml/badge.svg" alt="Сборка"></a>
  <a href="https://github.com/hellrunner/hlrn_autostart/releases/latest"><img src="https://img.shields.io/github/v/release/hellrunner/hlrn_autostart?color=721919&label=%D0%B2%D0%B5%D1%80%D1%81%D0%B8%D1%8F" alt="Версия"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-721919" alt="Лицензия MIT"></a>
</p>

![Советы](docs/advice.png)

## Что умеет
- **Советы** - что стоит отключить или отложить на твоём компьютере и почему. Только по тому, что реально есть в автозапуске.
- **Программы, задачи, службы** - весь автозапуск в одном окне с понятными описаниями и предупреждениями.
- **Задержка** - программа или задача запустится через столько секунд, сколько скажешь. Службы можно отложить средствами Windows, это около 2 минут.
- **Время загрузки** - сколько стартует Windows, до и после твоих изменений.
- **Кто тормозит** - какие программы сама Windows отметила как медленные при старте, с кнопкой "Отложить". Эти замеры видны и в советах.
- **Новое** - отметит, что добавилось в автозапуск с прошлого раза.
- **Отмена** - любой шаг или всё сразу. Записи не удаляются, системные доступны только для просмотра.

| Программы | Время загрузки | Настройки |
|---|---|---|
| ![Программы](docs/programs.png) | ![Время загрузки](docs/boot.png) | ![Настройки](docs/settings.png) |

*Снимки сделаны в демо-режиме, программы и цифры придуманы.*

## Как пользоваться
1. Скачай `hlrn_autostart.exe` со страницы [Releases](https://github.com/hellrunner/hlrn_autostart/releases/latest) и запусти.
2. Windows может показать "Система Windows защитила ваш компьютер": файл не подписан. Нажми "Подробнее" - "Выполнить в любом случае".
3. Начни с вкладки "Советы". Изменения подействуют при следующем входе в Windows.

Для задач, служб и записей "для всех пользователей" нужны права администратора, кнопка есть в окне. Просто посмотреть можно с ключом `--demo`: он ничего не читает и не меняет.

## Установка и удаление
Устанавливать не обязательно. "Настройки" - "Установить программу" копирует её в `%LOCALAPPDATA%\Programs\HLRN\autostart`, добавляет ярлык в "Пуск" и строку в "Установленные приложения". Там же потом будет "Удалить программу": можно вернуть автозапуск как было или оставить свои настройки.

## Как это работает
- **Выключение** - та же отметка, что ставит Диспетчер задач.
- **Задержка** - обычный запуск выключается, а в Планировщике, в папке `Autostart delays`, создаётся задача. Она работает и без этой программы.
- **Время загрузки** берётся из журнала самой Windows.
- **История и настройки** лежат в `%LOCALAPPDATA%\HLRN\autostart`. Если рядом с exe создать папку `data`, они будут в ней.
- Программа не висит в фоне и ничего не отправляет в интернет.

## Сборка
Нужен Rust `stable-x86_64-pc-windows-gnu` с компонентом `llvm-tools`.

```powershell
.\build.ps1        # target\release\hlrn_autostart.exe
.\build.ps1 test   # тесты
```

Интерфейс на [egui](https://github.com/emilk/egui). Иконки рисует `python assets\draw_icon.py preview.png`, вариант выбирается при сборке: `$env:HLRN_ICON='A'`, ещё есть C и D.

## Участие и лицензия
Нашёл ошибку или незнакомую программе запись - [напиши](https://github.com/hellrunner/hlrn_autostart/issues/new/choose). Как помочь с кодом - в [CONTRIBUTING.md](CONTRIBUTING.md), история версий - в [CHANGELOG.md](CHANGELOG.md).

Лицензия [MIT](LICENSE): можно пользоваться, менять и распространять, указав автора. Гарантий нет.
