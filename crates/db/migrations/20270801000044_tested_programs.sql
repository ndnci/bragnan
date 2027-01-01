-- The tests written for a program of an automation (ADR-0294): a file of their own, kept with the version.
ALTER TABLE automation_scripts ADD COLUMN tests text CHECK (char_length(tests) <= 100000);
-- They are written once the program works. The program itself still never changes in a version: nothing else is granted.
GRANT UPDATE (tests) ON automation_scripts TO bragnan_app;
