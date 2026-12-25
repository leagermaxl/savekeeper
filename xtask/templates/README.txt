SaveKeeper
==========

English text is below.

SaveKeeper находит важные файлы перед переустановкой Windows (сохранения игр,
настройки программ, ваши документы, окружение разработчика, системные настройки) и
сохраняет их в один бэкап. Исходные файлы программа только читает: не меняет, не
перемещает и не удаляет.

Нужна Windows 10 22H2 или Windows 11, 64-разрядная. Для компьютера с процессором ARM
скачайте архив, в имени которого есть aarch64, для остальных - x86_64.


Запуск
------

1. Распакуйте архив целиком в обычную папку или на флешку. Не запускайте программу
   прямо из архива: настройки не сохранятся.
2. Запустите savekeeper.exe. Установка не нужна.

Права администратора для запуска не нужны. Windows спросит разрешение, только если вы
сохраняете драйверы. Можно отказаться: бэкап продолжится без них.

Папку с программой и бэкап держите на диске, который не будет отформатирован при
переустановке, например на внешнем.

Что в архиве:
  savekeeper.exe               программа
  savekeeper-cli.exe           версия для командной строки, работает без окна
  LICENSE                      лицензия SaveKeeper (MIT)
  THIRD_PARTY_LICENSES.html    лицензии сторонних компонентов
  README.txt                   этот файл


Windows не даёт запустить программу (SmartScreen)
-------------------------------------------------

При первом запуске может появиться синее окно "Система Windows защитила ваш
компьютер". Так Windows встречает новые программы без цифровой подписи, а у SaveKeeper
её пока нет.

1. Проверьте, что архив подлинный (раздел "Проверка SHA256").
2. В синем окне нажмите "Подробнее", затем "Выполнить в любом случае".


Проверка SHA256
---------------

SHA256 - контрольная сумма файла. Если она совпала с опубликованной, архив скачался
без ошибок и его никто не подменил.

1. Откройте командную строку и выполните (подставьте путь к скачанному архиву):
     certutil -hashfile "C:\Downloads\SaveKeeper.zip" SHA256
2. Найдите свой архив в файле SHA256SUMS.txt или в описании той же версии на странице
   релизов:
     https://github.com/leagermaxl/savekeeper/releases
3. Сравните суммы. Регистр букв не важен.

Проверяйте сам архив .zip, а не файлы из него. Если суммы разные, не запускайте
программу и скачайте архив заново с этой страницы.


Антивирус удалил или заблокировал программу
-------------------------------------------

Антивирус может ошибочно принять новую программу без подписи за опасную. Проверьте
SHA256 архива. Если сумма совпала, восстановите файл из карантина или распакуйте архив
ещё раз и разрешите программу в настройках антивируса. Если не совпала, не запускайте
её.


Программа сообщает, что нет WebView2
------------------------------------

Окно SaveKeeper работает на компоненте Microsoft Edge WebView2 Runtime. В Windows 11 он
уже есть, в Windows 10 обычно тоже. Если его нет, программа сообщит об этом и предложит
открыть страницу загрузки. Установите WebView2 и запустите SaveKeeper снова:
  https://go.microsoft.com/fwlink/p/?LinkId=2124703

Без WebView2 работает savekeeper-cli.exe. Откройте командную строку в папке программы и
выполните, чтобы увидеть список команд:
  savekeeper-cli.exe --help


Где лежат настройки и данные
----------------------------

Рядом с savekeeper.exe. Они создаются при первом запуске:
  savekeeper.config.json       настройки
  savekeeper-data\             данные программы:
    logs\                        журналы за последние дни
    cache\                       загруженные данные, например список игр
    rules.d\                     ваши собственные правила поиска
    scans\                       последние отчёты о сканировании
    webview\                     служебные файлы окна программы

Если в папку программы нельзя записывать, настройки и данные лежат здесь:
  %LOCALAPPDATA%\SaveKeeper\
Эта папка находится на диске с Windows и при его форматировании пропадёт.

Бэкапы лежат отдельно, в папке, которую вы выбрали при сохранении.

В отчётах о сканировании есть имена и пути ваших файлов. Не передавайте папку
savekeeper-data посторонним.

Если вы сохранили в программе ключ API для облачного анализа, он лежит не в этих
файлах, а в диспетчере учётных данных Windows.


================================================================================


SaveKeeper finds important files before you reinstall Windows (game saves, program
settings, your documents, developer environment, system settings) and saves them to one
backup. It only reads the original files: it does not change, move or delete them.

You need 64-bit Windows 10 22H2 or Windows 11. For a computer with an ARM processor,
download the archive with aarch64 in its name; for any other, the one with x86_64.


Getting started
---------------

1. Extract the whole archive to an ordinary folder or a USB drive. Do not start the
   program from inside the archive: your settings will not be kept.
2. Start savekeeper.exe. There is nothing to install.

You do not need administrator rights to start it. Windows asks for permission only if
you save drivers. You can refuse: the backup goes on without them.

Keep the program folder and the backup on a drive that will not be formatted when you
reinstall Windows, such as an external one.

In the archive:
  savekeeper.exe               the program
  savekeeper-cli.exe           command-line version, works without a window
  LICENSE                      SaveKeeper license (MIT)
  THIRD_PARTY_LICENSES.html    licenses of third-party components
  README.txt                   this file


Windows does not let the program start (SmartScreen)
----------------------------------------------------

The first time you start the program, you may see a blue window, "Windows protected your
PC". Windows shows it for new programs without a digital signature, and SaveKeeper does
not have one yet.

1. Check that the archive is genuine (see "Checking the SHA256").
2. In the blue window, click "More info", then "Run anyway".


Checking the SHA256
-------------------

SHA256 is a checksum of a file. If it matches the published one, the archive was
downloaded without errors and nobody has replaced it.

1. Open Command Prompt and run (with the path to the archive you downloaded):
     certutil -hashfile "C:\Downloads\SaveKeeper.zip" SHA256
2. Find your archive in the file SHA256SUMS.txt or in the description of the same
   version on the releases page:
     https://github.com/leagermaxl/savekeeper/releases
3. Compare the checksums. Upper and lower case do not matter.

Check the .zip archive itself, not the files from it. If the checksums differ, do not
start the program, and download the archive again from that page.


Your antivirus deleted or blocked the program
---------------------------------------------

An antivirus can mistake a new program without a signature for a dangerous one. Check
the SHA256 of the archive. If it matches, restore the file from quarantine or extract
the archive again, and allow the program in the antivirus settings. If it does not
match, do not start the program.


The program says that WebView2 is missing
-----------------------------------------

The SaveKeeper window needs a Microsoft component, Edge WebView2 Runtime. Windows 11
already has it, and Windows 10 usually does too. If it is missing, the program tells you
and offers to open the download page. Install WebView2 and start SaveKeeper again:
  https://go.microsoft.com/fwlink/p/?LinkId=2124703

savekeeper-cli.exe works without WebView2. Open Command Prompt in the program folder and
run this to see the list of commands:
  savekeeper-cli.exe --help


Where settings and data are kept
--------------------------------

Next to savekeeper.exe. They are created when you first start the program:
  savekeeper.config.json       settings
  savekeeper-data\             program data:
    logs\                        logs of the last few days
    cache\                       downloaded data, such as the list of games
    rules.d\                     your own search rules
    scans\                       latest scan reports
    webview\                     internal files of the program window

If the program folder is not writable, settings and data are kept here:
  %LOCALAPPDATA%\SaveKeeper\
This folder is on the Windows drive and is lost if that drive is formatted.

Backups are kept separately, in the folder you chose when you made them.

Scan reports contain the names and paths of your files. Do not give the savekeeper-data
folder to people you do not trust.

If you saved an API key for cloud analysis in the program, it is not in these files but
in Windows Credential Manager.
