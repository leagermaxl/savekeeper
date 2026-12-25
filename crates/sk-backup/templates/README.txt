SaveKeeper - бэкап файлов и настроек
====================================

Это бэкап, который сделала программа SaveKeeper: файлы и настройки, выбранные перед
переустановкой Windows.

Что внутри:
  report.html    Отчёт: что сохранено и откуда, что сохранить не удалось, чек-лист
                 перед переустановкой. Открывается в любом браузере, интернет не нужен.
  manifest.json  Полный список файлов с исходными путями и контрольными суммами
                 BLAKE3, результат проверки бэкапа. Нужен программе SaveKeeper.
  files          Сохранённые файлы: по одной папке на каждую находку.
  registry       Ключи реестра в файлах .reg.
  system         Системные настройки и списки программ.
  logs           Журнал создания бэкапа: для сообщения об ошибке.
Папок, для которых ничего не сохранено, в бэкапе нет.

Как восстановить в SaveKeeper:
  Запустите SaveKeeper, выберите восстановление и укажите этот бэкап.

Как восстановить вручную:
{%- if zip %}
  1. Распакуйте архив в новую папку.
{%- else %}
  1. Скопируйте папку бэкапа на компьютер, чтобы не изменить сам бэкап.
{%- endif %}
  2. Откройте report.html. Для каждой находки там указано, где данные были и в какой
     папке бэкапа они лежат.
  3. Установите программу или игру и закройте её. Скопируйте содержимое папки из files
     туда, где данные были. Если там уже есть файлы, сначала сохраните их копию.
  4. Файлы .reg импортируются двойным щелчком. Они заменяют текущие значения в реестре,
     поэтому импортируйте только те, которые вам нужны.
  5. Файлы из папки system открывайте по одному: часть из них - списки для справки.

Обозначения в путях:
  {HOME}          папка пользователя, C:\Users\<имя>
  {APPDATA}       {HOME}\AppData\Roaming
  {LOCALAPPDATA}  {HOME}\AppData\Local
  {LOCALLOW}      {HOME}\AppData\LocalLow
  {DOCUMENTS}, {DESKTOP}, {DOWNLOADS}, {PICTURES}, {MUSIC}, {VIDEOS}, {SAVED_GAMES}
                  папки пользователя: "Документы", "Рабочий стол", "Загрузки",
                  "Изображения", "Музыка", "Видео", "Сохранённые игры"
  {ONEDRIVE}      папка OneDrive
  {PACKAGE:имя}   папка приложения из Microsoft Store: {LOCALAPPDATA}\Packages\имя_код
  {PUBLIC}, {PROGRAMDATA}, {WINDIR}
                  C:\Users\Public, C:\ProgramData, C:\Windows
  {PROGRAMFILES}, {PROGRAMFILES_X86}
                  C:\Program Files, C:\Program Files (x86)
  {DRIVE:D}       диск D:\, так же с другими буквами
  {STEAM}         папка, в которую установлен Steam
  {GAME_DIR}, {GAME_DIR_NAME}
                  папка, в которую установлена игра, и имя этой папки
  {STEAM_USERID}, {STORE_GAME_ID}
                  номер пользователя Steam и номер игры в магазине

Если в имени файла есть ~sk или знак % с двумя символами после него, SaveKeeper мог
изменить имя, потому что Windows его не допускает. Исходное имя записано в manifest.json
в поле original_name.
{% if encrypted %}
Шифрование:
  Этот бэкап создан с шифрованием: готовый файл имеет расширение .zip.age и открывается
  только с паролем. Пока он создавался, на том же диске временно лежала его
  незашифрованная копия. SaveKeeper её удаляет, но специальные программы иногда могут
  восстановить удалённые файлы. Если рядом остался файл .zip.partial, это незашифрованная
  копия: удалите её, когда убедитесь, что бэкап открывается.
{% else %}
Бэкап не зашифрован. В нём могут быть пароли, ключи и личные файлы: храните его там, где
к нему нет доступа у посторонних.
{% endif %}
Перед переустановкой системы проверьте, что бэкап открывается на другом устройстве.


SaveKeeper - backup of files and settings
=========================================

This is a backup made by the program SaveKeeper: files and settings selected before
reinstalling Windows.

What is inside:
  report.html    Report: what is saved and where it was, what could not be saved, a
                 checklist before the reinstallation. Opens in any browser, offline.
  manifest.json  Full list of the files with their original paths and BLAKE3 checksums,
                 and the result of the verification. SaveKeeper needs it.
  files          The saved files: one folder for every finding.
  registry       Registry keys as .reg files.
  system         System settings and lists of programs.
  logs           Log of the backup: for a bug report.
Folders for which nothing was saved are not in the backup.

To restore with SaveKeeper:
  Start SaveKeeper, choose to restore and select this backup.

To restore by hand:
{%- if zip %}
  1. Extract the archive into a new folder.
{%- else %}
  1. Copy the folder of the backup to the computer, so as not to change the backup.
{%- endif %}
  2. Open report.html. For every finding it tells where the data was and in which folder
     of the backup it is.
  3. Install the program or game and close it. Copy the content of the folder in files to
     the place where the data was. If there are files already, make a copy of them first.
  4. The .reg files are imported by a double click. They replace the current values in the
     registry, so import only those you need.
  5. Open the files in the folder system one by one: some are lists for reference.

Short names in the paths:
  {HOME}          the user folder, C:\Users\<name>
  {APPDATA}       {HOME}\AppData\Roaming
  {LOCALAPPDATA}  {HOME}\AppData\Local
  {LOCALLOW}      {HOME}\AppData\LocalLow
  {DOCUMENTS}, {DESKTOP}, {DOWNLOADS}, {PICTURES}, {MUSIC}, {VIDEOS}, {SAVED_GAMES}
                  user folders: Documents, Desktop, Downloads, Pictures, Music, Videos,
                  Saved Games
  {ONEDRIVE}      the OneDrive folder
  {PACKAGE:name}  the folder of a Microsoft Store app: {LOCALAPPDATA}\Packages\name_code
  {PUBLIC}, {PROGRAMDATA}, {WINDIR}
                  C:\Users\Public, C:\ProgramData, C:\Windows
  {PROGRAMFILES}, {PROGRAMFILES_X86}
                  C:\Program Files, C:\Program Files (x86)
  {DRIVE:D}       the drive D:\, the same with other letters
  {STEAM}         the folder where Steam is installed
  {GAME_DIR}, {GAME_DIR_NAME}
                  the folder where the game is installed, and the name of that folder
  {STEAM_USERID}, {STORE_GAME_ID}
                  the number of the Steam user and of the game in the store

If a file name has ~sk, or the sign % with two characters after it, SaveKeeper may have
changed the name because Windows does not allow it. The original name is in manifest.json
in the field original_name.
{% if encrypted %}
Encryption:
  This backup was made with encryption: the finished file has the extension .zip.age and
  opens only with the passphrase. While it was made, an unencrypted copy of it was on the
  same drive for a while. SaveKeeper deletes it, but special programs can sometimes
  recover deleted files. If there still is a .zip.partial file next to the backup, it is
  the unencrypted copy: delete it once you have checked that the backup opens.
{% else %}
The backup is not encrypted. It may hold passwords, keys and personal files: keep it where
nobody else has access to it.
{% endif %}
Before you reinstall the system, check that the backup opens on another device.
