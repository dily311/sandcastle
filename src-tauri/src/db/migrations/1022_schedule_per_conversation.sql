-- 대화별 일과 (M97-12): 캐릭터 출연진의 그 대화방 몫 일과는 phone_schedules의 'cast:<출연진 id>@<대화방 id>' 행.
-- 출연진이나 대화방을 지우면 그 몫도 지운다 (공통 일과 'cast:<id>'는 1006의 트리거가 지움)
CREATE TRIGGER cast_members_cleanup_room_schedules AFTER DELETE ON cast_members FOR EACH ROW BEGIN
  DELETE FROM phone_schedules WHERE substr(character_id, 1, length('cast:' || OLD.id || '@')) = 'cast:' || OLD.id || '@';
END;

CREATE TRIGGER conversations_cleanup_room_schedules AFTER DELETE ON conversations FOR EACH ROW BEGIN
  DELETE FROM phone_schedules WHERE character_id LIKE 'cast:%' AND substr(character_id, -length('@' || OLD.id)) = '@' || OLD.id;
END;
